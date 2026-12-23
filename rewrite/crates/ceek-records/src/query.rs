//! Typed claim queries over declared claim and entity records.
//!
//! A query in the tutorial `queries/*.json` form names a target type, optional
//! attribute filters and optional relations. Filters compare typed quantities
//! numerically and exact text by equality; ordered comparisons (`lt`, `le`,
//! `gt`, `ge`) are refused on non-quantity attributes by name. Relations follow
//! declared `ref` attributes in either direction and may be negated or nested.
//! A filter value may also name another attribute of the root target record.
//! Evaluation is pure over values and never reads storage or calls a model.
use alloc::boxed::Box;
use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::cmp::Ordering;
use core::fmt;
use corpus_protocol::{Citation, Refusal};
use serde::{Deserialize, Deserializer, Serialize, Serializer, de};

/// An exact decimal quantity, canonicalised so `1.0` and `1.00` compare equal.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Quantity(String);

impl Quantity {
    /// Parse an exact decimal quantity, accepting an optional exponent.
    ///
    /// Exponents are expanded into the canonical decimal spelling. Empty,
    /// non-numeric and unreasonably long inputs are refused rather than
    /// guessed.
    pub fn parse(raw: &str) -> Result<Self, Refusal> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Err(Refusal::Invalid("quantity must not be empty".into()));
        }
        let (negative, rest) = match trimmed.as_bytes()[0] {
            b'-' => (true, &trimmed[1..]),
            b'+' => (false, &trimmed[1..]),
            _ => (false, trimmed),
        };
        let (mantissa, exponent) = match rest.find(['e', 'E']) {
            Some(index) => {
                let raw_exponent = &rest[index + 1..];
                if raw_exponent.is_empty() {
                    return Err(Refusal::Invalid(format!("not a quantity: {raw}")));
                }
                let exponent = raw_exponent
                    .parse::<i32>()
                    .map_err(|_| Refusal::Invalid(format!("not a quantity: {raw}")))?;
                if exponent.abs() > 1000 {
                    return Err(Refusal::Invalid(format!(
                        "quantity exponent is too large: {raw}"
                    )));
                }
                (&rest[..index], exponent)
            }
            None => (rest, 0),
        };
        let mut parts = mantissa.split('.');
        let integer = parts.next().unwrap_or("");
        let fraction = parts.next();
        if parts.next().is_some() {
            return Err(Refusal::Invalid(format!("not a quantity: {raw}")));
        }
        if !integer.bytes().all(|b| b.is_ascii_digit()) {
            return Err(Refusal::Invalid(format!("not a quantity: {raw}")));
        }
        if let Some(fraction) = fraction
            && (fraction.is_empty() || !fraction.bytes().all(|b| b.is_ascii_digit()))
        {
            return Err(Refusal::Invalid(format!("not a quantity: {raw}")));
        }
        if integer.is_empty() && fraction.is_none_or(str::is_empty) {
            return Err(Refusal::Invalid(format!("not a quantity: {raw}")));
        }
        let mut digits = String::with_capacity(integer.len() + fraction.map_or(0, str::len));
        digits.push_str(integer);
        if let Some(fraction) = fraction {
            digits.push_str(fraction);
        }
        let leading = digits.bytes().take_while(|byte| *byte == b'0').count();
        let digits = &digits[leading..];
        if digits.is_empty() {
            return Ok(Self(String::from("0")));
        }
        let decimal = integer.len() as i32 + exponent - leading as i32;
        let length = digits.len() as i32;
        let mut canonical = String::new();
        if negative {
            canonical.push('-');
        }
        if decimal <= 0 {
            canonical.push_str("0.");
            for _ in 0..(-decimal) {
                canonical.push('0');
            }
            canonical.push_str(digits);
        } else if decimal >= length {
            canonical.push_str(digits);
            for _ in 0..(decimal - length) {
                canonical.push('0');
            }
        } else {
            let split = decimal as usize;
            canonical.push_str(&digits[..split]);
            canonical.push('.');
            canonical.push_str(&digits[split..]);
        }
        if canonical.contains('.') {
            let trimmed = canonical.trim_end_matches('0');
            let trimmed = trimmed.strip_suffix('.').unwrap_or(trimmed);
            if trimmed.len() < canonical.len() {
                canonical.truncate(trimmed.len());
            }
        }
        Ok(Self(canonical))
    }

    /// The canonical decimal spelling.
    pub fn as_str(&self) -> &str {
        &self.0
    }

    fn parts(&self) -> (bool, &str, &str) {
        let negative = self.0.starts_with('-');
        let body = if negative { &self.0[1..] } else { &self.0[..] };
        match body.split_once('.') {
            Some((integer, fraction)) => (negative, integer, fraction),
            None => (negative, body, ""),
        }
    }

    fn cmp_numeric(&self, other: &Self) -> Ordering {
        let (left_negative, left_integer, left_fraction) = self.parts();
        let (right_negative, right_integer, right_fraction) = other.parts();
        let left_zero = left_integer == "0" && left_fraction.is_empty();
        let right_zero = right_integer == "0" && right_fraction.is_empty();
        let left_sign = if left_zero {
            0
        } else if left_negative {
            -1
        } else {
            1
        };
        let right_sign = if right_zero {
            0
        } else if right_negative {
            -1
        } else {
            1
        };
        if left_sign != right_sign {
            return left_sign.cmp(&right_sign);
        }
        if left_sign == 0 {
            return Ordering::Equal;
        }
        let magnitude = left_integer
            .len()
            .cmp(&right_integer.len())
            .then_with(|| left_integer.cmp(right_integer))
            .then_with(|| compare_fractions(left_fraction, right_fraction));
        if left_sign < 0 {
            magnitude.reverse()
        } else {
            magnitude
        }
    }
}

fn compare_fractions(left: &str, right: &str) -> Ordering {
    let left = left.as_bytes();
    let right = right.as_bytes();
    for index in 0..left.len().max(right.len()) {
        let a = left.get(index).copied().unwrap_or(b'0');
        let b = right.get(index).copied().unwrap_or(b'0');
        match a.cmp(&b) {
            Ordering::Equal => {}
            other => return other,
        }
    }
    Ordering::Equal
}

impl Serialize for Quantity {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        if !self.0.contains('.') {
            if let Ok(value) = self.0.parse::<i64>() {
                return serializer.serialize_i64(value);
            }
            if let Ok(value) = self.0.parse::<u64>() {
                return serializer.serialize_u64(value);
            }
        }
        match self.0.parse::<f64>() {
            Ok(value) if value.is_finite() => serializer.serialize_f64(value),
            _ => serializer.serialize_str(&self.0),
        }
    }
}

struct QuantityVisitor;

impl de::Visitor<'_> for QuantityVisitor {
    type Value = Quantity;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a decimal quantity")
    }

    fn visit_i64<E: de::Error>(self, value: i64) -> Result<Self::Value, E> {
        Quantity::parse(&value.to_string()).map_err(E::custom)
    }

    fn visit_u64<E: de::Error>(self, value: u64) -> Result<Self::Value, E> {
        Quantity::parse(&value.to_string()).map_err(E::custom)
    }

    fn visit_f64<E: de::Error>(self, value: f64) -> Result<Self::Value, E> {
        if !value.is_finite() {
            return Err(E::custom("quantity must be finite"));
        }
        Quantity::parse(&format!("{value}")).map_err(E::custom)
    }
}

impl<'de> Deserialize<'de> for Quantity {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_any(QuantityVisitor)
    }
}

/// A typed attribute value: exact text or a quantity.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum QueryValue {
    Number(Quantity),
    Text(String),
}

impl QueryValue {
    fn as_quantity(&self) -> Option<Quantity> {
        match self {
            Self::Number(quantity) => Some(quantity.clone()),
            Self::Text(text) => Quantity::parse(text).ok(),
        }
    }

    fn as_text(&self) -> String {
        match self {
            Self::Text(text) => text.clone(),
            Self::Number(quantity) => quantity.as_str().to_string(),
        }
    }
}

/// The declared attribute shape of one type.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AttributeKind {
    Text,
    Quantity,
    Ref(String),
}

/// The declared attributes of one claim or entity type.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct QueryType {
    pub attributes: BTreeMap<String, AttributeKind>,
}

/// Declared types and attributes used to refuse unknown query names.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct QuerySchema {
    pub types: BTreeMap<String, QueryType>,
}

/// One record offered to [`evaluate`], pinned to its own citations.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct QueryRecord {
    pub id: String,
    #[serde(rename = "type")]
    pub r#type: String,
    #[serde(default)]
    pub attributes: BTreeMap<String, QueryValue>,
    #[serde(default)]
    pub citations: Vec<Citation>,
    #[serde(default)]
    pub entity: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub identity: Option<String>,
}

/// A filter value: a literal, or another attribute of the root target record.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum FilterValue {
    Target(FilterTarget),
    Literal(QueryValue),
}

/// A filter that reads the named attribute from the root target record.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FilterTarget {
    pub target: String,
}

/// One attribute filter. `negate` inverts the comparison result.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Filter {
    pub attribute: String,
    pub op: String,
    pub value: FilterValue,
    #[serde(default)]
    pub negate: bool,
}

/// One relation constraint over a declared `ref` attribute.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Relation {
    pub relation: String,
    pub other_type: String,
    #[serde(default)]
    pub negate: bool,
    #[serde(default, rename = "where")]
    pub where_: Option<Box<WhereClause>>,
}

/// Filters and nested relations applied to a current record.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WhereClause {
    #[serde(default)]
    pub filters: Vec<Filter>,
    #[serde(default)]
    pub relations: Vec<Relation>,
}

/// A typed claim query in the tutorial `queries/*.json` form.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ClaimQuery {
    pub target_type: String,
    #[serde(default)]
    pub filters: Vec<Filter>,
    #[serde(default)]
    pub relations: Vec<Relation>,
    #[serde(default = "default_aggregate")]
    pub aggregate: String,
}

fn default_aggregate() -> String {
    String::from("none")
}

/// One matching target record, carrying its id, attributes and citations.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct QueryRow {
    pub id: String,
    pub attributes: BTreeMap<String, QueryValue>,
    pub citations: Vec<Citation>,
}

/// Every matching row count before the limit, plus the ordered limited rows.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct QueryResult {
    pub total: usize,
    pub rows: Vec<QueryRow>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Op {
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
}

impl Op {
    fn parse(raw: &str) -> Result<Self, Refusal> {
        match raw {
            "eq" => Ok(Self::Eq),
            "ne" => Ok(Self::Ne),
            "lt" => Ok(Self::Lt),
            "le" => Ok(Self::Le),
            "gt" => Ok(Self::Gt),
            "ge" => Ok(Self::Ge),
            other => Err(Refusal::Invalid(format!("unknown operator {other}"))),
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Eq => "eq",
            Self::Ne => "ne",
            Self::Lt => "lt",
            Self::Le => "le",
            Self::Gt => "gt",
            Self::Ge => "ge",
        }
    }

    fn ordered(self) -> bool {
        matches!(self, Self::Lt | Self::Le | Self::Gt | Self::Ge)
    }
}

fn attribute_kind<'a>(
    schema: &'a QuerySchema,
    type_name: &str,
    attribute: &str,
) -> Result<&'a AttributeKind, Refusal> {
    let ty = schema
        .types
        .get(type_name)
        .ok_or_else(|| Refusal::Unknown(format!("type {type_name}")))?;
    ty.attributes
        .get(attribute)
        .ok_or_else(|| Refusal::Unknown(format!("attribute {type_name}.{attribute}")))
}

fn validate_where(
    schema: &QuerySchema,
    where_: &WhereClause,
    current_type: &str,
    root_type: &str,
) -> Result<(), Refusal> {
    for filter in &where_.filters {
        let kind = attribute_kind(schema, current_type, &filter.attribute)?;
        let op = Op::parse(&filter.op)?;
        if op.ordered() && !matches!(kind, AttributeKind::Quantity) {
            return Err(Refusal::Invalid(format!(
                "ordered comparison {} on non-quantity attribute {current_type}.{}",
                op.label(),
                filter.attribute
            )));
        }
        match &filter.value {
            FilterValue::Target(target) => {
                let target_kind = attribute_kind(schema, root_type, &target.target)?;
                if op.ordered() && !matches!(target_kind, AttributeKind::Quantity) {
                    return Err(Refusal::Invalid(format!(
                        "ordered comparison {} on non-quantity target attribute {root_type}.{}",
                        op.label(),
                        target.target
                    )));
                }
            }
            FilterValue::Literal(value) => {
                if matches!(kind, AttributeKind::Quantity) && value.as_quantity().is_none() {
                    return Err(Refusal::Invalid(format!(
                        "attribute {current_type}.{} is a quantity; value {value:?} is not",
                        filter.attribute
                    )));
                }
            }
        }
    }
    for relation in &where_.relations {
        validate_relation(schema, relation, current_type, root_type)?;
    }
    Ok(())
}

fn validate_relation(
    schema: &QuerySchema,
    relation: &Relation,
    current_type: &str,
    root_type: &str,
) -> Result<(), Refusal> {
    let (rel_type, attr) = relation
        .relation
        .split_once('.')
        .ok_or_else(|| Refusal::Unknown(format!("relation {}", relation.relation)))?;
    if rel_type.is_empty() || attr.is_empty() {
        return Err(Refusal::Unknown(format!("relation {}", relation.relation)));
    }
    let kind = attribute_kind(schema, rel_type, attr)
        .map_err(|_| Refusal::Unknown(format!("relation {}", relation.relation)))?;
    let AttributeKind::Ref(of) = kind else {
        return Err(Refusal::Invalid(format!(
            "attribute {rel_type}.{attr} is not a ref relation"
        )));
    };
    if !schema.types.contains_key(&relation.other_type) {
        return Err(Refusal::Unknown(format!("type {}", relation.other_type)));
    }
    if rel_type == current_type {
        if of != &relation.other_type {
            return Err(Refusal::Invalid(format!(
                "relation {} does not connect {current_type} and {}",
                relation.relation, relation.other_type
            )));
        }
    } else if rel_type == relation.other_type {
        if of != current_type {
            return Err(Refusal::Invalid(format!(
                "relation {} does not connect {current_type} and {}",
                relation.relation, relation.other_type
            )));
        }
    } else {
        return Err(Refusal::Invalid(format!(
            "relation {} does not connect {current_type} and {}",
            relation.relation, relation.other_type
        )));
    }
    if let Some(where_) = &relation.where_ {
        validate_where(schema, where_, &relation.other_type, root_type)?;
    }
    Ok(())
}

fn validate_query(schema: &QuerySchema, query: &ClaimQuery) -> Result<(), Refusal> {
    if !schema.types.contains_key(&query.target_type) {
        return Err(Refusal::Unknown(format!("type {}", query.target_type)));
    }
    if query.aggregate != "none" {
        return Err(Refusal::Invalid(format!(
            "unsupported aggregate {}",
            query.aggregate
        )));
    }
    let where_ = WhereClause {
        filters: query.filters.clone(),
        relations: query.relations.clone(),
    };
    validate_where(schema, &where_, &query.target_type, &query.target_type)
}

fn fold_identity(value: &str) -> String {
    value
        .chars()
        .flat_map(char::to_lowercase)
        .filter(|ch| ch.is_alphanumeric() || *ch == '_')
        .collect()
}

struct Index<'a> {
    entities: BTreeMap<(&'a str, &'a str), Vec<&'a QueryRecord>>,
    references: BTreeMap<(&'a str, &'a str), BTreeMap<String, Vec<&'a QueryRecord>>>,
}

impl<'a> Index<'a> {
    fn new(records: &'a [QueryRecord]) -> Self {
        let mut entities: BTreeMap<(&str, &str), Vec<&QueryRecord>> = BTreeMap::new();
        let mut references: BTreeMap<(&str, &str), BTreeMap<String, Vec<&QueryRecord>>> =
            BTreeMap::new();
        for record in records {
            if record.entity
                && let Some(identity) = &record.identity
            {
                entities
                    .entry((record.r#type.as_str(), identity.as_str()))
                    .or_default()
                    .push(record);
            }
            for (attr, value) in &record.attributes {
                let folded = match value {
                    QueryValue::Text(text) => fold_identity(text),
                    QueryValue::Number(quantity) => fold_identity(quantity.as_str()),
                };
                references
                    .entry((record.r#type.as_str(), attr.as_str()))
                    .or_default()
                    .entry(folded)
                    .or_default()
                    .push(record);
            }
        }
        Self {
            entities,
            references,
        }
    }

    fn related<'b>(&'b self, current: &'b QueryRecord, relation: &Relation) -> Vec<&'a QueryRecord>
    where
        'a: 'b,
    {
        let Some((rel_type, attr)) = relation.relation.split_once('.') else {
            return Vec::new();
        };
        if rel_type == current.r#type {
            let Some(value) = current.attributes.get(attr) else {
                return Vec::new();
            };
            let folded = fold_identity(&value.as_text());
            self.entities
                .get(&(relation.other_type.as_str(), folded.as_str()))
                .cloned()
                .unwrap_or_default()
        } else if rel_type == relation.other_type {
            if !current.entity {
                return Vec::new();
            }
            let Some(identity) = &current.identity else {
                return Vec::new();
            };
            self.references
                .get(&(relation.other_type.as_str(), attr))
                .and_then(|by_value| by_value.get(identity))
                .cloned()
                .unwrap_or_default()
        } else {
            Vec::new()
        }
    }
}

fn compare_quantities(actual: &Quantity, op: Op, expected: &Quantity) -> bool {
    let ordering = actual.cmp_numeric(expected);
    match op {
        Op::Eq => ordering == Ordering::Equal,
        Op::Ne => ordering != Ordering::Equal,
        Op::Lt => ordering == Ordering::Less,
        Op::Le => ordering != Ordering::Greater,
        Op::Gt => ordering == Ordering::Greater,
        Op::Ge => ordering != Ordering::Less,
    }
}

fn compare_values(actual: &QueryValue, op: Op, expected: &QueryValue, quantity: bool) -> bool {
    if quantity {
        let Some(left) = actual.as_quantity() else {
            return false;
        };
        let Some(right) = expected.as_quantity() else {
            return false;
        };
        compare_quantities(&left, op, &right)
    } else {
        let left = actual.as_text();
        let right = expected.as_text();
        match op {
            Op::Eq => left == right,
            Op::Ne => left != right,
            _ => false,
        }
    }
}

fn filter_matches(
    schema: &QuerySchema,
    filter: &Filter,
    record: &QueryRecord,
    root: &QueryRecord,
) -> Result<bool, Refusal> {
    let kind = attribute_kind(schema, &record.r#type, &filter.attribute)?;
    let op = Op::parse(&filter.op)?;
    let quantity = matches!(kind, AttributeKind::Quantity);
    let actual = record.attributes.get(&filter.attribute);
    let result = match &filter.value {
        FilterValue::Target(target) => {
            let expected = root.attributes.get(&target.target);
            match (actual, expected) {
                (Some(actual), Some(expected)) => compare_values(actual, op, expected, quantity),
                _ => false,
            }
        }
        FilterValue::Literal(value) => {
            let expected = if quantity {
                QueryValue::Number(value.as_quantity().ok_or_else(|| {
                    Refusal::Invalid(format!(
                        "attribute {}.{} is a quantity; value is not",
                        record.r#type, filter.attribute
                    ))
                })?)
            } else {
                QueryValue::Text(value.as_text())
            };
            match actual {
                Some(actual) => compare_values(actual, op, &expected, quantity),
                None => false,
            }
        }
    };
    Ok(if filter.negate { !result } else { result })
}

fn where_matches(
    schema: &QuerySchema,
    where_: &WhereClause,
    record: &QueryRecord,
    root: &QueryRecord,
    index: &Index<'_>,
) -> Result<bool, Refusal> {
    for filter in &where_.filters {
        if !filter_matches(schema, filter, record, root)? {
            return Ok(false);
        }
    }
    for relation in &where_.relations {
        let related = index.related(record, relation);
        let mut matched = false;
        for candidate in related {
            let satisfied = match &relation.where_ {
                Some(where_) => where_matches(schema, where_, candidate, root, index)?,
                None => true,
            };
            if satisfied {
                matched = true;
                break;
            }
        }
        let keep = if relation.negate { !matched } else { matched };
        if !keep {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Evaluate one typed query over claim and entity records.
///
/// Every declared type, attribute, relation and operator is validated before
/// any record is considered. Rows are ordered by record id, `total` counts all
/// matches before `limit`, and a zero limit is refused. Target-valued filters
/// read the root target record's own attribute at any nesting depth.
pub fn evaluate(
    schema: &QuerySchema,
    records: &[QueryRecord],
    query: &ClaimQuery,
    limit: usize,
) -> Result<QueryResult, Refusal> {
    validate_query(schema, query)?;
    if limit == 0 {
        return Err(Refusal::Invalid("limit must be greater than zero".into()));
    }
    let index = Index::new(records);
    let where_ = WhereClause {
        filters: query.filters.clone(),
        relations: query.relations.clone(),
    };
    let mut matched = Vec::new();
    for record in records {
        if record.r#type != query.target_type {
            continue;
        }
        if where_matches(schema, &where_, record, record, &index)? {
            matched.push(record);
        }
    }
    matched.sort_by(|left, right| left.id.cmp(&right.id));
    let total = matched.len();
    let rows = matched
        .into_iter()
        .take(limit)
        .map(|record| QueryRow {
            id: record.id.clone(),
            attributes: record.attributes.clone(),
            citations: record.citations.clone(),
        })
        .collect();
    Ok(QueryResult { total, rows })
}
