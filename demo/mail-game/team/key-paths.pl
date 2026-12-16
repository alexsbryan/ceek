#!/usr/bin/perl
# The email paths a key's "Rests on" lines name, one per line, as
# mailbox/folder/number. Reads the lines on stdin.
#
# Keys name paths in short forms after a first full one:
#   delainey-d/all_documents/544. (copies discussion_threads/154., sent/514.); 543. (...)
#   "deleted_items/162, 161 and 158"
# A folder path without a mailbox takes the last mailbox named;
# a bare number ("543.") takes the folder of the last path named outside
# brackets, since the bracketed ones are copies in other folders. Reading only
# full paths, the desk ceiling's Q20 found 12 of its emails (2026-12-14).
use strict;
use warnings;

my $seg = qr/[A-Za-z0-9_][A-Za-z0-9_.-]*/;
# The mailbox and folder last named carry to the next line: desk Q15 names
# dasovich-j/all_documents once and then starts each bullet with bare numbers.
# With KEY_ITEMS set, each path is printed after its line number and a tab.
my ($user, $folder, $last) = ('', '', '');
my (@users, @folders);
# With the maildir in KEY_ROOT, a short path or number that names no file
# is looked for in the mailboxes and folders named before it.
my $root = $ENV{KEY_ROOT} // '';
sub uniq { my %s; my @o; for (reverse @_) { unshift @o, $_ unless $s{$_}++ } @o }
while (my $line = <STDIN>) {
    my ($depth, $end) = (0, -1);
    my $tag = $ENV{KEY_ITEMS} ? "$.\t" : '';
    # "8068./8069." is two emails, not a folder named 8068.
    $line =~ s{(?<![\w/])(\d+)\./(\d+)\.}{$1. $2.}g;
    # A token: a bracket, a path (seg/seg/.../number), or a bare number
    # ending in a dot and not part of a date, time, sum or version.
    while ($line =~ m{(\()|(\))|((?:$seg/)+)(\d+)\.?(?![\d/:])|(?<![\w\$/.,:-])(\d+)\.(?=[\s;,)]|$)|(?:,|\band\b)\s*(\d+)\.?(?![\d/:])}g) {
        my ($at, $to) = ($-[0], $+[0]);    # before any other match moves them
        if (defined $1) { $depth++; next }
        if (defined $2) { $depth-- if $depth > 0; next }
        if (defined $3) {
            my ($dir, $n) = ($3, $4);
            my @parts = grep { length } split m{/}, $dir;
            my $f;
            if ($parts[0] =~ /^[a-z]+-[a-z]$/) {
                $user = $parts[0];
                $f = join('/', @parts);
            } elsif ($user ne '') {
                # "notes_inbox/105." takes the mailbox named last, or an
                # earlier one where that email is a file; "board/24." after
                # "kitchen-l/_americas/board/34." is a folder one level down.
                my @try;
                for my $u (reverse uniq(@users, $user)) {
                    push @try, join('/', $u, @parts);
                    push @try, map { substr($_, length($root) + 1) } grep { -d } glob(join('/', $root, $u, '*', @parts)) if $root ne '';
                }
                ($f) = grep { $root ne '' && -f "$root/$_/$n." } @try;
                $f //= join('/', $user, @parts);
            } else {
                $f = join('/', @parts);    # no mailbox named yet: as written (a one-mailbox record)
            }
            ($user) = split m{/}, $f if $user ne '' || $f =~ m{^[a-z]+-[a-z]/};
            push @users, $user if $user ne '';
            $folder = $f if $depth == 0;
            $last = $f;
            push @folders, $f;
            $end = $to;
            print "$tag$f/$n\n";
            next;
        }
        my $n = defined $5 ? $5 : $6;
        # "August 28." is a date, not an email.
        next if substr($line, 0, $at) =~ /\b(?:Jan|Feb|Mar|Apr|May|Jun|Jul|Aug|Sep|Oct|Nov|Dec)[a-z]*\.?\s*$/;
        # "162, 161 and 158": a list continues the folder named just before
        # it, bracketed or not; a lone bare number continues an unbracketed one.
        my $f;
        if (defined $6) {
            # Only straight after a path or list item: "Oct 9, 2001" is no list.
            next unless $end >= 0 && substr($line, $end, $at - $end) =~ /^\s*$/;
            $end = $to;
            $f = $last;
        } elsif ($depth == 0 && $folder ne '') {
            $f = $folder;
        } else {
            next;
        }
        # Desk Q15 goes back to dasovich-j/all_documents after naming
        # sanders-r/iso__pricecaps/153.: a number that is no file in the folder
        # meant is taken from the last folder named where it is one.
        if ($root ne '' && !-f "$root/$f/$n.") {
            my ($g) = grep { -f "$root/$_/$n." } reverse uniq(@folders);
            if (defined $g) { $f = $g; $folder = $g if $depth == 0; $last = $g }
        }
        print "$tag$f/$n\n";
    }
}
