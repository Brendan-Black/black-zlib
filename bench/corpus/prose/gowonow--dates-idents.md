# Spec: dates and identities

No code, no pseudocode, no identifiers from git's source.

Sources: black-box runs of the reference git 2.47.3 (oracle sessions below; "now" fixed with `GIT_TEST_DATE_NOW` where
the result depends on it); RFC 2822 and ISO 8601 for the strict formats; the C library's `strftime` conversions in the
C locale (POSIX) for `--date=format:`.

## 1. Purpose and boundary

This module turns text into times, times into text, and settles who is acting (the identity written into commits,
tags and reflog entries). It covers:

- the **strict reader**: the forms accepted in `GIT_AUTHOR_DATE`, `GIT_COMMITTER_DATE` and wherever a date must be
  exact;
- the **loose reader** ("yesterday", "2.weeks.ago", "last friday noon") behind seam S010, used by `--since`,
  `--until`, `--before`, `--after`, `@{<date>}`, expiry settings and `commit --date` when the strict reader fails;
- the **output formats** of `--date=<format>` (used fully from M4 on, defined here);
- the **identity**: name and email from the environment, configuration and the system, and when to refuse them.

It stops at:

- the clock itself (seam S003);
- the config keys that choose a default format (`log.date`, `blame.date`) and the commands that print dates: their
  own specs (M4);
- mail maps (`.mailmap`: `mailmap.md`, M1) and signing identities (M5);
- the advice a porcelain command prints about an implicit identity (M5).

## 2. Observable interface

### 2.1 Environment

| Variable | Meaning |
|---|---|
| `GIT_AUTHOR_NAME`, `GIT_AUTHOR_EMAIL` | the author's name and email; set (even empty) beats every other source |
| `GIT_COMMITTER_NAME`, `GIT_COMMITTER_EMAIL` | the committer's, likewise |
| `GIT_AUTHOR_DATE`, `GIT_COMMITTER_DATE` | the date of each, read strictly (B10); unset or empty means now |
| `EMAIL` | an email to use when configuration gives none (B23) |
| `GIT_TEST_DATE_NOW` | seconds since the epoch to use as "now" for the loose reader and for `relative` and `human` output; read as a decimal prefix (no digits means 0). It does not change the default date of new identities, which always come from the real clock (seam S003) |
| `TZ` | the local time zone, used for local output formats, for dates read without an offset, and for "now"'s offset |

### 2.2 Configuration

| Key | Meaning |
|---|---|
| `user.name`, `user.email` | the default identity for both roles |
| `author.name`, `author.email` | the author only; an empty value counts as not set |
| `committer.name`, `committer.email` | the committer only; an empty value counts as not set |
| `user.useConfigOnly` | boolean; when true, never guess a name or email from the system (B24) |

A key from this list set with no value (implicit true) is refused (config spec E04013), for example `-c user.name`.

### 2.3 The identity line

```text
ident   = name SP "<" email ">" SP seconds SP offset
seconds = 1*DIGIT                       ; seconds since 1970-01-01T00:00:00Z
offset  = ( "+" / "-" ) 4DIGIT          ; hhmm east of UTC
```

`git var GIT_AUTHOR_IDENT` and `git var GIT_COMMITTER_IDENT` print it (with a newline); they are the simplest oracles
for this spec.

```text
$ GIT_AUTHOR_NAME='  <we>ird;
>  "x" ' GIT_AUTHOR_EMAIL=' <x@y> ' GIT_AUTHOR_DATE='[cut: moment of git's] -0700' git var GIT_AUTHOR_IDENT
weird; "x <x@y> [cut: moment of git's] -0700
$ GIT_AUTHOR_NAME=a GIT_AUTHOR_EMAIL= GIT_AUTHOR_DATE='[cut: moment of git's] -0700' git var GIT_AUTHOR_IDENT
a <> [cut: moment of git's] -0700
```

### 2.4 `--date=<format>`

The format names, each optionally followed by `-local`:

| Name | Also | Example for [cut: moment of git's] -0700 |
|---|---|---|
| `default` | | `[cut: moment of git's]` |
| `relative` | | `22 years ago` |
| `human` | | `Apr 7 2005` (depends on now, B33) |
| `iso8601` | `iso` | `[cut: moment of git's]` |
| `iso8601-strict` | `iso-strict` | `[cut: moment of git's]` |
| `rfc2822` | `rfc` | `[cut: moment of git's]` |
| `short` | | `2005-04-07` |
| `raw` | | `[cut: moment of git's] -0700` |
| `unix` | | `[cut: moment of git's]` |
| `format:<text>` | | `strftime`-style text (B35) |

Also: `local` is `default-local`; `auto:<format>` means `<format>` when standard output is a terminal or a pager is in
use, `default` otherwise. Any other name, or a known name followed by anything but `-local` (`iso-bogus`, `shortx`,
`local-iso`), is fatal (E04054, exit 128). `format` without its colon is fatal (E04055, exit 128).

```text
$ git log -1 --format=%ad --date=iso-strict      # committed at [cut: moment of git's] +0000
[cut: moment of git's]Z
$ git log -1 --format=%ad --date=bogus
fatal: unknown date format bogus
```

## 3. Formats

### 3.1 Time-zone names known to the readers

A word matching one of these (case-insensitive; three or more letters of the name, or the whole name) gives the
offset, unless an offset was already known. Daylight names are one hour ahead of their standard partner, as the
reference counts them.

| Names | Offset | Names | Offset |
|---|---|---|---|
| IDLW | -1200 | GMT, UTC, Z, WET | +0000 |
| NT | -1100 | BST | +0100 |
| CAT, HST | -1000 | CET, MET, MEWT, FWT | +0100 |
| HDT | -0900 | MEST, CEST, MESZ, FST | +0200 |
| YST | -0900 | EET | +0200 |
| YDT, PST | -0800 | EEST | +0300 |
| PDT, MST | -0700 | WAST | +0700 |
| MDT, CST | -0600 | WADT, CCT | +0800 |
| CDT, EST | -0500 | JST | +0900 |
| EDT | -0400 | EAST, GST | +1000 |
| AST | -0300 | EADT | +1100 |
| ADT | -0200 | NZT, NZST, IDLE | +1200 |
| WAT | -0100 | NZDT | +1300 |

### 3.2 Month and weekday names

English, case-insensitive. A word is a month or weekday when it is a prefix of the full name of at least three letters
(`Apr`, `Apri`, `April`; `Thu`, `Thurs`, `Thursday`, `Thursdays`). The word ends at the first byte that is not a letter
or digit; if a letter or digit differs from the name, it is not a match (`Aprilx`, `7th` as a word are not names).

### 3.3 Output building blocks

- Weekday and month abbreviations: the first three letters of the English names.
- Day of month in `default`, `human` and `rfc2822`: no padding (`7`, not `07`). Everywhere else two digits.
- Offset: sign, two-digit hours, two-digit minutes (`+0530`); `iso-strict` writes `+05:30`, and `Z` for an offset of
  zero (including a stored `-0000`).
- The `-local` forms convert the time to the local zone (`TZ`) and use that zone's offset at that moment.

## 4. Behaviour rules

### The strict reader

The strict reader takes text and gives seconds and an offset, or refuses. It reads the text from left to right up to
the end or the first LF, in pieces: a run of letters, a run of digits (possibly with separators, below), a sign
directly followed by a digit, or any other single byte (skipped). It collects year, month, day, hour, minute, second
and offset, each initially unknown.

- **B1. Raw form.** Text that is `@`, digits, one space, `+` or `-`, exactly four digits, then the end or a LF, is
  taken as it stands: seconds and offset, no range check on the seconds (`@0 +0000` is the epoch). The offset's
  digits are hhmm, not checked for range.
- **B2. Letters.** A month name sets the month; a weekday name is noted and otherwise ignored; a zone name (3.1) sets
  the offset if none is known; `AM` or `PM` (exactly two letters) adjusts an hour already read (hour mod 12, plus 12
  for PM); `T` directly followed by a digit, before any hour is known, starts a compact ISO time (B6); any other word
  is skipped.
- **B3. Seconds since the epoch.** A number of 100000000 or more, read before any other field, is seconds since the
  epoch in UTC; an offset read later is attached to it but does not shift it.
- **B4. Numbers with separators.** A number followed by `:`, `-`, `/` or `.` and a digit is read with the next one or
  two numbers joined by the same separator:
    - `:` is a time `h:m[:s]` (seconds default to 0); hours 0 to 24, minutes 0 to 59, seconds 0 to 60. Once a date is
      known, a `.` and digits after the seconds are a fraction and are skipped. A time out of range is not a time; the
      first number is then read alone (B5).
    - `-`, `/`, `.` give a date from `a`, `b` and an optional `c`, trying in order: when `a` > 70, year-month-day, then
      year-day-month; then (separator not `.`) month/day/year; then day/month/year; then (separator `.` only)
      month.day.year. Months are 1 to 12 and days 1 to 31 (with no check against the month: `Feb 30` is 2 March,
      `Apr 31` is 1 May). The year: none means the current year; 1970 to 2099 as given; 71 to 99 means 19xx; 0 to 37
      means 20xx; anything else fails the try. A month/day/year or day/month/year try with a known clock time also
      fails when the date would be more than ten days after now. When every try fails, the first number is read alone
      (B5) and the rest is read on.
- **B5. Numbers alone,** by their count of digits:
    - 8 digits: a compact date `YYYYMMDD`;
    - 6 digits: a compact time `HHMMSS`, then a fraction after `.` is skipped;
    - after a compact-ISO `T` (B2), 4 digits `HHMM` or 2 digits `HH` are the time, when a date is known;
    - 4 digits: at most 1400 and no offset known yet, an offset `hhmm` east of UTC (`0200` is `+0200`); else 1901 to
      2099 is the year; else ignored;
    - 3, 5 or 7 digits: ignored;
    - 1 or 2 digits: 1 to 31 is the day if no day is known; else, two digits with no year known: under 10 (with a day
      known) is 20xx, 70 or more is 19xx; else 1 to 12 is the month if no month is known; else ignored.
- **B6. Signed numbers.** `+` or `-` followed by digits is an offset: four digits `hhmm`, or two digits `hh`
  optionally followed by `:mm` (exactly two digits). Hours under 24 and minutes under 60 are taken; anything else is
  ignored (the date is then read as if no offset were given). An offset replaces any earlier one, a zone name's
  included.
- **B7. Completing.** Year, month, day, hour, minute and second must all be known; a text that leaves any of them
  unknown is refused. That includes a date without a day (`Apr 2005 10:00:00`): we refuse it (E04053 where the
  reader is used for the environment), and where a caller allows the loose reader too (B11), the loose reader then
  reads it. This fixes a reference bug, decided by the user: the reference accepts a missing day and lands two days
  before the 1st of the month (`Apr 2005 10:00:00` is 30 March, `Mar 2004 10:00:00` is 28 February); see section 9.
  The year must be 1970 to 2099. Without an offset, the date is local time in the zone of `TZ` and the offset is
  that zone's at that moment. The result is the given time minus the offset; it must be at or after the epoch and at
  or before 2099-12-31T23:59:59Z, else the text is refused.
- **B8. Refusal.** Anything that does not complete is refused: E04053 where the reader is used for the environment.

```text
$ for d in '[cut: moment of git's] -0700' '@[cut: moment of git's]' '[cut: moment of git's]' '[cut: moment of git's]' \
>          '[cut: moment of git's] +2' '[cut: moment of git's]' '7 April 2005 10:13 PM' \
>          'Apr 7 2005 22:13 EDT' '20050407T2213' '2005-04-07' '99999999' '4/7/37 10:00' '4/7/38 10:00' \
>          'Feb 30 2005 10:00:00' '2005-31-12 10:00:00' 'Apr 2005 10:00:00' '[cut: moment of git's] 0200'; do
>   printf '%-34s %s\n' "[$d]" "$(GIT_COMMITTER_DATE="$d" git var GIT_COMMITTER_IDENT 2>&1 | sed 's/^C <c@e> //')"
> done                                       # TZ=UTC
[[cut: moment of git's] -0700]                 [cut: moment of git's] -0700
[@[cut: moment of git's]]                      [cut: moment of git's] +0000
[[cut: moment of git's]]        1112904793 +0200
[[cut: moment of git's]]          [cut: moment of git's] -0200
[[cut: moment of git's] +2]           [cut: moment of git's] +0000
[[cut: moment of git's]]  1112904793 +0200
[7 April 2005 10:13 PM]            [cut: moment of git's] +0000
[Apr 7 2005 22:13 EDT]             [cut: moment of git's] -0400
[20050407T2213]                    [cut: moment of git's] +0000
[2005-04-07]                       fatal: invalid date format: 2005-04-07
[99999999]                         fatal: invalid date format: 99999999
[4/7/37 10:00]                     2122711200 +0000
[4/7/38 10:00]                     fatal: invalid date format: 4/7/38 10:00
[Feb 30 2005 10:00:00]             1109757600 +0000
[2005-31-12 10:00:00]              1136023200 +0000
[Apr 2005 10:00:00]                1112176800 +0000          (ours: refused, B7)
[[cut: moment of git's] 0200]                  [cut: moment of git's] +0200
$ TZ=America/New_York GIT_COMMITTER_DATE='[cut: moment of git's]' git var GIT_COMMITTER_IDENT
C <c@e> [cut: moment of git's] -0400
```

The last strict probes are worth keeping as a test table: `4/7/70 10:00` gives `15933600` (1970-07-04: every date try
fails, so `4` is the day, `7` the month and `70` the year), and `12/31/2026 10:00` is accepted though more than ten
days ahead (the time is read after the date, so the future check does not apply).

### The loose reader (seam S010)

The loose reader never refuses outright: it returns a time and says whether it understood anything. It starts from
now (`GIT_TEST_DATE_NOW` or the clock) in local time, with year, month and day unknown and the clock time taken from
now. It keeps one **pending number** (initially none).

- **B11. Strict first.** Where a caller allows both (expiry dates, `commit --date`, `--since` and the like), the
  strict reader is tried first; the loose reader runs only when it refuses.
- **B12. Digits.** On a run of digits, the pending number is first settled (B16). Then a number with separators is
  read as in B4 (with the future check, the clock time being known). Otherwise the number becomes the pending number,
  unless it has a leading zero and more than two digits (`[cut: text of git's]` ignores the `0002`).
- **B13. Words.** A word is a run of letters; other bytes are skipped. In this order:
    - a month name (3.2) sets the month;
    - `yesterday`: one day back from the point reached so far, date fields filled in from it;
    - `noon`, `midnight`, `tea`: settle the pending number, then set the time to 12:00:00, 00:00:00 or 17:00:00; if
      the hour reached so far is earlier than that, go back one day first ("noon" at 09:00 is yesterday's noon);
    - `PM`, `AM`: with a pending number, that number is the hour (minutes and seconds 0), else the current hour is
      used; PM gives hour mod 12 plus 12, AM hour mod 12;
    - `never`: the epoch (all fields from 1970-01-01 00:00:00 local);
    - `now`: fills the date fields from the point reached so far;
    These special words must be spelled out in full (case-insensitive).
    - with no pending number: `one` to `ten` set the pending number; `last` sets it to 1; any other word is ignored
      (so `friday` alone, `a week ago`, `eleven days ago`, `fortnight` change nothing);
    - with a pending number n: a unit word matching all of its name but perhaps the last letter (`second`/`seconds`,
      `minute`/`minutes`, `hour`/`hours`, `day`/`days`, `week`/`weeks`), or one of the abbreviations `sec`, `secs`,
      `min`, `mins`, `hr`, `hrs` (ours: the reference does not know them, B18), goes back n units from the point reached;
      a weekday name goes back to the n-th such weekday before today (counting today as not yet past: if today is
      that weekday, n weeks back); `month`/`months` (5 letters or more) goes back n calendar months, keeping the day;
      `year`/`years` (4 letters or more) goes back n years; anything else is ignored. Each of these clears the pending
      number.
- **B14. Units are relative to the point reached.** Going back is applied to the time assembled so far, in local
  time, with daylight-saving handled by the local zone (going back a day across a change keeps the wall-clock time).
- **B15. End.** The pending number is settled (B16). Date fields still unknown come from now; if the month is later
  than now's month, the year is now's year minus one. The result is that local time.
- **B16. Settling a pending number:** if no day is known and it is under 32, it is the day; else if no month is known
  and it is under 13, the month; else if no year is known: 1970 to 2099 as given, 70 to 99 means 19xx, under 38
  means 20xx (others ignored).
- **B17. Understood or not.** The reading counts as understood when any digit run, month, special word, number word,
  `last`, unit, weekday, `months` or `years` was met. Callers that must refuse (`--type=expiry-date`, expiry keys)
  refuse an ununderstood text; the others (`--since` and friends) use the result, which is now.
- **B18. Unit abbreviations (a fixed reference bug).** Given a pending number followed by `sec`, `secs`, `min`,
  `mins`, `hr` or `hrs`, then it goes back that many seconds, minutes or hours (B13). The reference does not know these
  words, ignores them, and later settles the number as the day of the month (B16): `30 sec ago` is the 30th of this
  month, `5 min ago` the 5th, `2 hrs ago` the 2nd. We fix that, decided by the user (section 9). With now at
  2026-12-09 15:30:45 UTC: `30 sec ago` is 15:30:15, `5 min ago` 15:25:45, `2 hrs ago` 13:30:45, the same day.

```text
$ for d in now yesterday noon midnight tea 'yesterday noon' 'last friday' friday '2 fridays ago' \
>          3.days.ago 'three days ago' 'a week ago' '6 months ago' 'last year' 5h '30 sec ago' \
>          'Dec 25' 'Dec 02' '[cut: text of git's]' 5pm 17:00 '3pm yesterday' never garbage 12/25 1.6.2025 15 2025; do
>   t=$(GIT_TEST_DATE_NOW=1796830245 git rev-parse --since="$d"); t=${t#--max-age=}
>   printf '%-16s %s\n' "[$d]" "$(date -u -d @$t '+%a %F %T')"
> done                                       # TZ=UTC; now is Wed 2026-12-09 15:30:45
[now]            Wed 2026-12-09 15:30:45
[yesterday]      Tue 2026-12-08 15:30:45
[noon]           Wed 2026-12-09 12:00:00
[midnight]       Wed 2026-12-09 00:00:00
[tea]            Tue 2026-12-08 17:00:00
[yesterday noon] Tue 2026-12-08 12:00:00
[last friday]    Fri 2026-12-04 15:30:45
[friday]         Wed 2026-12-09 15:30:45
[2 fridays ago]  Fri 2026-11-27 15:30:45
[3.days.ago]     Sun 2026-12-06 15:30:45
[three days ago] Sun 2026-12-06 15:30:45
[a week ago]     Wed 2026-12-09 15:30:45
[6 months ago]   Tue 2026-06-09 15:30:45
[last year]      Tue 2025-12-09 15:30:45
[5h]             Sat 2026-12-05 15:30:45
[30 sec ago]     Wed 2026-12-30 15:30:45      (ours: Wed 2026-12-09 15:30:15, B18)
[Dec 25]         Fri 2026-12-25 15:30:45
[Dec 02]         Wed 2026-12-02 15:30:45
[[cut: text of git's]]       Wed 2026-12-09 15:30:45
[5pm]            Wed 2026-12-09 17:00:00
[17:00]          Wed 2026-12-09 17:00:00
[3pm yesterday]  Tue 2026-12-08 15:00:00
[never]          Thu 1970-01-01 00:00:00
[garbage]        Wed 2026-12-09 15:30:45
[12/25]          Fri 2025-12-12 15:30:45
[1.6.2025]       Sun 2025-06-01 15:30:45
[15]             Tue 2026-12-15 15:30:45
[2025]           Tue 2025-12-09 15:30:45
```

(`12/25` is refused as month/day because 25 December is more than ten days ahead and 25 is no month; then `12` is
the day and `25` the year 2025.)

### Output

- **B30. `raw`** is seconds, a space and the stored offset; **`unix`** is the seconds alone. Neither depends on the
  zone (`raw-local` shows the local offset instead).
- **B31. `default`**: weekday, month, day, `hh:mm:ss`, year, offset, separated by single spaces, in the stored offset
  (`-local`: in local time, without the offset).
- **B32. `relative`**, from the difference between now (`GIT_TEST_DATE_NOW` or the clock) and the time, in seconds;
  "s" is dropped when the number is 1:
    - in the future: `in the future`;
    - under 90 seconds: `<n> seconds ago`;
    - else minutes, rounded to nearest (half up), under 90: `<n> minutes ago`;
    - else hours, rounded, under 36: `<n> hours ago`;
    - else days, rounded, under 14: `<n> days ago`;
    - under 70 days: `<n> weeks ago` with n = (days + 3) / 7 rounded down;
    - under 365 days: `<n> months ago` with n = (days + 15) / 30 rounded down;
    - under 1825 days: total months = (days x 24 + 365) / 730 rounded down; `<y> years, <m> months ago` (or
      `<y> years ago` when m is 0; "year" and "month" singular for 1);
    - else `<n> years ago` with n = (days + 183) / 365 rounded down.
- **B33. `human`**: compares the time (in its own offset, or local for `-local`) with now (in local time):
    - same year, month and day: the `relative` text;
    - otherwise seconds are never shown, and the offset is shown only when it differs from now's local offset and
      the date itself is hidden;
    - same year and month, and the day is within the five days before today: weekday and `hh:mm` (`Tue 17:30`, plus
      the offset if it differs);
    - same year otherwise (later days of the month included): weekday, month, day, `hh:mm` (`Fri Dec 4 17:30`);
    - another year: month, day, year (`Dec 9 2025`).
- **B34. `iso8601`**, **`iso8601-strict`**, **`rfc2822`**, **`short`** as in 2.4 and 3.3.
- **B35. `format:<text>`**: the text is passed through the C library's `strftime` conversions of the C locale, in the
  stored offset (`format-local:` in local time), with three conversions handled first: `%z` is the offset as `+hhmm`,
  `%s` is the seconds since the epoch, and `%Z` is empty unless `-local` (then the local zone's abbreviation). `%%` is
  `%`. Unknown conversions are copied as written (`%q` stays `%q`; a lone `%` at the end stays). An empty text gives
  empty output. The glibc extensions seen in the reference (`%-d`, `%_d`, `%^a`, `%P`, `%k`, `%l`, `%E`, `%O`
  modifiers) are part of the format.
- **B36. Out-of-range times.** A time that cannot be shown in the stored offset (beyond what the system's time type
  holds, or before the epoch once the offset is applied) is fatal when printing (E04056); a stored date the reader
  cannot turn into calendar fields at all is shown as the epoch, `Thu Jan 1 00:00:00 1970 +0000`.

```text
$ for f in default relative human iso iso-strict rfc short raw unix local iso-local 'format:%F %T %z %Z|%a %j %s %%'; do
>   printf '%-30s %s\n' "$f" "$(GIT_TEST_DATE_NOW=1796830245 git log -1 --format=%ad --date="$f" HEAD)"
> done                                       # HEAD dated 1796830000 +0530, TZ=UTC
default                        Wed Dec 9 20:56:40 2026 +0530
relative                       4 minutes ago
human                          4 minutes ago
iso                            2026-12-09 20:56:40 +0530
iso-strict                     2026-12-09T20:56:40+05:30
rfc                            Wed, 9 Dec 2026 20:56:40 +0530
short                          2026-12-09
raw                            1796830000 +0530
unix                           1796830000
local                          Wed Dec 9 15:26:40 2026
iso-local                      2026-12-09 15:26:40 +0000
format:%F %T %z %Z|%a %j %s %% 2026-12-09 20:56:40 +0530 |Wed 343 1796830000 %
```

Relative and human output against a fixed now (1796830245, Wed 2026-12-09 15:30:45 UTC; second column offset +0000,
the human column dated with offset +0000):

```text
seconds before now   relative              human
-100                 in the future         in the future
89                   89 seconds ago        89 seconds ago
90                   2 minutes ago         2 minutes ago
149                  2 minutes ago         2 minutes ago
150                  3 minutes ago         3 minutes ago
5370                 2 hours ago           2 hours ago
129600               2 days ago            Tue 03:30
1209600              2 weeks ago           Wed Nov 25 15:30
6048000              2 months ago          Wed Sep 30 15:30
31536000             1 year ago            Dec 9 2025
47000000             1 year, 6 months ago  Jun 13 2025
157680000            5 years ago           Dec 10 2021
1000000000           32 years ago          Apr 2 1995
```

With the date stored at +0200 instead, a day ago shows `Tue 17:30 +0200`, and five days ago `Fri Dec 4 17:30`.

### Identities

- **B20. Name, in order:** `GIT_<ROLE>_NAME` when set (even empty); else `<role>.name` when not empty; else
  `user.name` when set in any configuration (even empty); else the system user's full name (B22).
- **B21. Email, in order:** `GIT_<ROLE>_EMAIL` when set (even empty); else `<role>.email` when not empty; else
  `user.email` when set (even empty); else `EMAIL` when not empty; else a made-up address (B23).
- **B22. The system name:** the user account's full-name field up to its first comma, with each `&` replaced by the
  login name with its first letter in upper case, trimmed of white space. With no account entry, the name is
  `Unknown` and counts as guessed badly.
- **B23. The made-up email:** the login name (`unknown` with no account entry), `@`, and then the first line of
  `/etc/mailname` when that file exists and is readable; else the host name when it contains a dot; else the host's
  canonical DNS name when that contains a dot; else the host name followed by `.(none)`, which counts as guessed badly
  (as does a host name that cannot be read: `(none)`).
- **B24. `user.useConfigOnly`.** When true, and no `*.name` key (user, author or committer, for either role) is set in
  configuration, a strict use with no name from the environment is refused (E04060); likewise for email with any
  `*.email` key (E04059). `EMAIL` does not count as configuration.
- **B25. Cleaning.** Both name and email lose leading and trailing "crud": bytes up to and including space, and `,`,
  `:`, `;`, `<`, `>`, `"`, `\`, `'`. Inside, `<`, `>` and LF are removed. Nothing else changes (a trailing `.` is
  kept).
- **B26. Strict uses** (commits, tags, `commit-tree`, `git var GIT_AUTHOR_IDENT` and `git var GIT_COMMITTER_IDENT`,
  merges, notes; everything that writes an object, and printing one identity by name) refuse, exit 128, with a hint
  telling the user to set `user.name` and `user.email`
  (`--global`, or without it for this repository only):
    - an email that was guessed badly (E04057);
    - a name that was guessed badly (E04058);
    - an empty name (E04061), the hint shown only when the name came from the system; an empty email is allowed;
    - a name made only of crud (E04062).
  The order of checks: email source, email guess, then name source, name guess, empty name, crud name.
- **B27. Lax uses** (reflog entries, and `git var -l`, which lists both identities): no refusal; an empty name becomes
  the login name, a name made only of crud is printed empty, a guessed email (badly or not, and with
  `user.useConfigOnly`) is used as it is. The date is not lax: a bad `GIT_<ROLE>_DATE` is still fatal (B28).

```text
$ git -c user.useConfigOnly=true var -l | grep IDENT          # no email set, host "grius"
GIT_COMMITTER_IDENT=sy <sy@grius.(none)> 1797193591 -0700
GIT_AUTHOR_IDENT=sy <sy@grius.(none)> 1797193591 -0700
$ git -c user.name=';;' -c user.email=b@c var -l | grep IDENT
GIT_COMMITTER_IDENT= <b@c> 1797193591 -0700
$ GIT_COMMITTER_DATE=garbage git -c user.name=a -c user.email=b@c var -l
fatal: invalid date format: garbage                            (exit 128)
```
- **B28. The date.** A non-empty `GIT_<ROLE>_DATE` is read strictly (B1 to B7); a refusal is fatal (E04053) in both
  strict and lax uses. Unset or empty means now from the clock (S003, not `GIT_TEST_DATE_NOW`) with the local offset.
- **B29. Explicitly given.** An email counts as given (for porcelain advice in M5) when it comes from the environment,
  from configuration or from `EMAIL`; a name likewise from the environment or configuration.

```text
$ git -c user.name=U -c user.email=u@e -c author.name=AN -c committer.email=ce@e var GIT_AUTHOR_IDENT
AN <u@e> [cut: moment of git's] -0700
$ git -c user.name=U -c user.email=u@e -c author.name=AN -c committer.email=ce@e var GIT_COMMITTER_IDENT
U <ce@e> [cut: moment of git's] -0700
$ GIT_AUTHOR_EMAIL=a@b git -c user.useConfigOnly=true var GIT_AUTHOR_IDENT 2>&1 | tail -1
fatal: no name was given and auto-detection is disabled
$ git -c user.name= -c user.email=u@e var GIT_AUTHOR_IDENT 2>&1 | tail -1      # GIT_AUTHOR_NAME unset
fatal: empty ident name (for <u@e>) not allowed
$ GIT_COMMITTER_NAME= git update-ref refs/heads/a HEAD; cat .git/logs/refs/heads/a
0000000000000000000000000000000000000000 33e958287f2bb24d8e91d282be13404e5439f08b sy <c@e> [cut: moment of git's] -0700
$ unset GIT_AUTHOR_EMAIL; git var GIT_AUTHOR_IDENT 2>&1 | tail -1                 # host "grius", no mailname
fatal: unable to auto-detect email address (got 'sy@grius.(none)')
```

## 5. Edge cases and hostile input

- **Huge numbers** in dates: a seconds value that does not fit (more than 2099-12-31 once the offset is applied, or
  beyond 64 bits) is refused by the strict reader, never wrapped. Out-of-range days and months fail that try only.
- **Negative seconds** (`@-5 +0000`, `-5 +0000`): refused.
- **Garbage**: the strict reader refuses; the loose reader returns now and "not understood".
- **Embedded LF**: the strict reader stops at the first LF and ignores the rest.
- **Offsets out of range** (`+2400`, `+0099`, `+12345`, `+1`): ignored, the zone then comes from `TZ`.
- **Leap seconds**: second 60 is accepted (it rolls into the next minute); hour 24 is accepted (the next day's 00).
- **Identity bytes**: names and emails may hold any bytes but `<`, `>`, LF after cleaning; non-UTF-8 bytes pass
  through unchanged.
- **Hostile `format:` text**: output length is bounded only by the format; a format with thousands of conversions must
  still work (the reference grows its buffer).
- **`GIT_TEST_DATE_NOW`** with junk: read as its leading digits, 0 when there are none.

## 6. Messages and exit codes

Our wording, with codes. They stay in the config area, continuing its numbers (E04053 to E04062), as the lead
decided: no area of their own.

| Code | Meaning | Our message | Exit |
|---|---|---|---|
| E04053 | Date in the environment not readable | `error[E04053]: cannot read the date '<text>' (from <VARIABLE>)` | 128 |
| E04054 | Unknown date format name | `error[E04054]: unknown date format '<text>'` | 128 |
| E04055 | `format` without its colon | `error[E04055]: a custom date format is written format:<text>` | 128 |
| E04056 | Time cannot be shown | `error[E04056]: the time <seconds> <offset> is out of range` | 128 |
| E04057 | Email guessed badly | `error[E04057]: no email address is set, and '<guess>' is not a real one` | 128 |
| E04058 | Name guessed badly | `error[E04058]: no name is set, and '<guess>' is not a real one` | 128 |
| E04059 | No email and guessing is off | `error[E04059]: no email address is set, and user.useConfigOnly forbids guessing one` | 128 |
| E04060 | No name and guessing is off | `error[E04060]: no name is set, and user.useConfigOnly forbids guessing one` | 128 |
| E04061 | Empty name | `error[E04061]: the name for <email> is empty` | 128 |
| E04062 | Name made only of crud | `error[E04062]: the name '<name>' has nothing left once punctuation is removed` | 128 |

The hint for E04057 to E04061 is our own text, uncoded. Reference lines (for `tests/support/messages.map`):

| Reference line (prefix) | Ours |
|---|---|
| `fatal: invalid date format: ...` | E04053 |
| `fatal: unknown date format ...` | E04054 |
| `fatal: date format missing colon separator: ...` | E04055 |
| `fatal: Timestamp+tz too large: ...`, `fatal: Timestamp before Unix epoch: ...`, `fatal: Timestamp too large for this system: ...` | E04056 |
| `fatal: unable to auto-detect email address ...` | E04057 |
| `fatal: unable to auto-detect name ...` | E04058 |
| `fatal: no email was given and auto-detection is disabled` | E04059 |
| `fatal: no name was given and auto-detection is disabled` | E04060 |
| `fatal: empty ident name (for <...>) not allowed` | E04061 |
| `fatal: name consists only of disallowed characters: ...` | E04062 |
| `Author identity unknown`, `Committer identity unknown`, `*** Please tell me who you are.`, `Run`, the two `git config --global user...` lines, `to set your account's default identity.`, `Omit --global to set the identity only in this repository.` | `-` |

Output of every format (2.4, B30 to B35) and identity lines (2.3) are machine-read and keep the reference's form
exactly.

## 7. Seams

- **S003 Clock:** the wall reading with the local offset for new identities (B28), and "now" for the loose reader and
  the relative forms. `GIT_TEST_DATE_NOW` is read at the entry point and given to the date code as now (it is not a
  change to the clock seam, in the same way as `GIT_AUTHOR_DATE`).
- **S010 Human date reading:** the loose reader, B11 to B18. The strict reader and the output formats are concrete:
  their results are fixed.
- No seam for identities: the account and host lookups (B22, B23) read the system through the standard library and
  `/etc/mailname`; tests drive identities through the environment.

## 8. Tests

Differential tests (imported, ignored until M1): the commit-tree scenario (empty `GIT_AUTHOR_NAME` and
`GIT_AUTHOR_EMAIL`, an RFC 2822 `GIT_AUTHOR_DATE`, `author.name` beating `user.name`, an empty `author.*` falling back
to `user.*`, an empty `user.name` refused rather than guessed); the update-ref scenario's dated and odd-identity
reflog entries (ISO 8601 and RFC 2822 committer dates, `@5 +0100`, a name full of `<`, `>`, quotes and a newline,
an empty committer email). Many later tests fix dates with `GIT_TEST_DATE_NOW` and the two date variables (the gc
and expiry scenarios, stash dates).

Git's scripts in scope, by name: `t0007-git-var`, `t7518-ident-corner-cases`, `t7517-per-repo-email`,
`t1100-commit-tree-options`; later milestones lean on this spec in `t7509-commit-authorship`, `t4212-log-corrupt`,
`t4205-log-pretty-formats`, `t6300-for-each-ref`, `t0101-at-syntax`, `t1410-reflog`. (`t0006-date` is out of scope:
it drives an internal test helper; its cases are worth turning into our unit tables, from black-box runs.)

Unit tests to write:

- a strict-reader table: every row of the sessions above, with TZ=UTC and TZ=America/New_York;
- a loose-reader table at the fixed now of section 4, generated from the reference with `git rev-parse --since=` and
  `GIT_TEST_DATE_NOW`, in UTC and in a zone with daylight saving;
- output tables for every format, `-local` variant and the relative and human thresholds above;
- identity: every source order in B20 and B21, cleaning (B25), each refusal of B26.

Fuzzer seeds: random dates built from the pieces of 3.1, 3.2 and B4 to B6, compared against the reference with
`git var` (strict) and `git rev-parse --since` (loose); random `format:` strings compared with `git log`.

## 9. Deliberately left out

- **macOS and Windows identity sources** (the system email query, Windows' rule that both name and email be given
  explicitly).
- **Locales**: day and month names, `%c`, `%x` and `%X` are the C locale's only (English, `[cut: moment of git's]`,
  `04/07/05`, `22:13:13`).
- **Dates before 1970 or after 2099** in the strict reader, as the reference refuses them.
- **Two date-reading bugs of the reference, fixed** (decided by the user; deliberate differences):
  - **a date without a day** (B7): the reference accepts `Apr 2005 10:00:00` as 30 March; we refuse it in the strict
    reader, and the loose reader (where allowed) reads it with today's day of the month. Expected test impact: the
    strict-reader row `Apr 2005 10:00:00` of section 4 differs (`git var` with it in `GIT_COMMITTER_DATE` fails with
    E04053 where the reference prints an identity), and `--since` with such a text gives another time. No
    differential scenario and no in-scope script uses a date without a day; the fuzzers' random strict dates skip
    texts with a month and year but no day.
  - **"N sec ago" read as a day of the month** (B18): `sec`, `secs`, `min`, `mins`, `hr` and `hrs` are units for us.
    Expected test impact: the loose-reader row `30 sec ago` of section 4 differs, as do any `5 min ago` and `2 hrs
    ago`. No differential scenario and no in-scope script uses these words (the reference's own date test script,
    which might, is out of scope); the fuzzers' random loose dates leave the six words out.

## 10. Open questions

None. Closed:

1. **Code range** (lead): dates and identities keep their codes in the config area, E04053 to E04062 (section 6).
2. **Quirks of the loose reader** (user): `30 sec ago` (and `min`, `hr`) is fixed (B18); the other quirks (`friday`
   meaning now, `12/25` meaning a day in the previous year) are matched.
3. **The missing-day quirk** (user): fixed; a date without a day is refused by the strict reader (B7).
4. **`/etc/mailname`** (lead): kept (B23).
5. **`var -l`:** a lax use of identities (B27), probed; `var <name>` is strict (B26).

## Error codes allocated

From the register (`specs/errors.md`), which is the authority. In the config area; reserved for this spec's future
codes: E04200 to E04249.

| Code | Meaning |
|---|---|
| E04053 | Date in the environment not readable |
| E04054 | Unknown date format name |
| E04055 | `format` without its colon |
| E04056 | Time cannot be shown |
| E04057 | Email guessed badly |
| E04058 | Name guessed badly |
| E04059 | No email and guessing is off |
| E04060 | No name and guessing is off |
| E04061 | Empty name |
| E04062 | Name made only of crud |
