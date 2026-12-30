<img src="assets/beehive.png" align="right" width="120" alt="beehive" />

# beeswax

*Mind your own Beeswax!*

A terminal-based personal information manager inspired by [Lotus Agenda](https://en.wikipedia.org/wiki/Lotus_Agenda). It is strongly recommended that you consult the resources at Bob Newell's [Lotus Agenda Wiki](https://agenda.bobnewell.net/) to learn more. [Beeswax](https://waxandwane.org/beeswax/) organizes items into views and categories and stores everything in a single `.bwx` file that can optionally be AES-256-GCM encrypted.

There's still a huge amount of work to do, but I am now using Beeswax at both home (Linux) and the office (Windows) to do real work. I've put it here mostly so that it's easier to get on to my office laptop.

## Features

- **Items** — items live in a global pool and are assigned to one or more categories
- **Views, sections, columns** — views present filtered, sorted slices of that data in named sections; columns present additional category assignments.
- **Category Manager** — hierarchical category tree with rename, create, delete, reorder
- **View Manager** — switch view, rename, create, delete
- **Menus** — a bar along the top of the screen; Alt plus a letter drops the menu of that name open underneath it, with each entry's shortcut key beside it
- **Notes** — per-item notes opened in `$EDITOR` (defaults to `notepad.exe` on Windows)
- **Search** — `/` searches forward, `?` searches backward; matches both item text and section heads; `n`/`N` repeat in same/opposite direction with wrap-around
- **Undo / Redo** — session-length undo / redo
- **Encryption** — optional AES-256-GCM file encryption with Argon2id key derivation
- **Color schemes** — eight built-in themes plus a fully custom, editable, hex-color scheme

## Installation

### Download a binary

Pre-compiled binaries for Linux (x86\_64, static), macOS (x86\_64 and Apple Silicon), and Windows (x86\_64) are attached to each [nightly release](../../releases/tag/nightly).

### Build from source

Requires Rust 1.85 or later (edition 2024).

```sh
git clone https://github.com/rpmohn/beeswax.git
cd beeswax
cargo build --release
# binary at target/release/beeswax
```

Or install directly into `~/.cargo/bin`:

```sh
cargo install --git https://github.com/rpmohn/beeswax.git
```

## Usage

```sh
beeswax notes.bwx              # open or create a plain file
beeswax --encrypt secrets.bwx  # open or create an encrypted file
```

When opening an encrypted file beeswax prompts for the password before entering the TUI. When creating one with `--encrypt` it prompts for a new password and confirmation.

## Key Reference

Navigation is vi-style throughout: `hjkl` movement, `i`/`o`/`O` to start
editing, and `/` to search. Arrow keys, Home/End/PgUp/PgDn and all F-keys work
everywhere as well, so nothing requires the vi bindings.

The modifiers divide up as follows. Unprefixed keys are vi verbs and motions
acting on the item under the cursor. **Shift** gives the reverse or the larger
version of the unshifted key; the calendar's `H`/`J`/`K`/`L` are the plainest
case of the larger, a year and a month where the bare letters give a day and a
week. **Alt** has two jobs, split by the kind of key:
a letter opens the menu of that name — or re-aims an open menu at it — and a
direction adds structure around the items — a section or a column. Structural editing follows VimOutliner, which
leaves it to plain vim: `o`/`O` to make a sibling, `>>`/`<<` to change its
level.

**Ctrl** is the one that does not reduce to a sentence. It carries five jobs:

| Job | Keys |
|---|---|
| Whole-file commands | `Ctrl+S` save, `Ctrl+Q` quit, `Ctrl+P` print — the File menu's three keys. Save and quit are the only two keys no dialog can refuse; print opens a dialog of its own, so every dialog above it refuses that one |
| Whole-view commands | `Ctrl+Z` undo, `Ctrl+Y` / `Ctrl+R` redo, `Ctrl+PgUp` / `Ctrl+PgDn` to cycle views |
| Move the structure, not the cursor | Ctrl plus a direction: a column across the view, a category through the tree, a section or a view up and down the list that holds it (View Properties, the View Manager) |
| A coarser step than the bare key | `Ctrl+F` / `Ctrl+B` by the screenful and `Ctrl+Home` / `Ctrl+End` to the ends of the view. The calendar's month and year steps belonged here until they moved to Shift |
| The text-field editor | `Ctrl+U` / `Ctrl+K` / `Ctrl+Y` / `Ctrl+A` / `Ctrl+E` and `Ctrl+←` / `Ctrl+→`, in every field that takes text |

Two of those beeswax chose: acting on more than the item under the cursor, and
moving a piece of structure. The rest are conventions a terminal user already
has in their fingers — vi's paging, the usual `Ctrl+Home`/`Ctrl+End`, emacs'
line editing — kept because breaking them would cost more than the tidiness is
worth. The calendar's month and year steps were the one place Ctrl meant
something only beeswax defined, and they have since moved to Shift, which
leaves nothing on Ctrl that is beeswax's own invention.

Where a Ctrl chord would collide, the narrower meaning wins: `Ctrl+Y` is a yank
inside a text field and redo outside one, and `Ctrl+E` is end-of-line in a field
rather than anything to do with the view.

[KEYS.pdf](KEYS.pdf) is the same material condensed for printing — every
binding in the app, in two pages. It is built from [KEYS.tex](KEYS.tex) with
`pdflatex KEYS.tex`.

[MODKEYS.pdf](MODKEYS.pdf) is the companion analysis: every binding in
`src/ui/input.rs` grouped by modifier and measured against the division of
labour above, with a numbered finding for each place the code and that
division disagree. It is built from [MODKEYS.tex](MODKEYS.tex) the same way.
A finding that gets fixed is removed rather than struck through, so the list
is always what is still open and the numbers shift between revisions; the
page footer names both the commit the survey was taken at and the one the
current revision tracks.

### View screen — moving around

| Key | Action |
|-----|--------|
| ↑ / ↓ or k / j | Move up / down |
| ← / → or h / l or Tab / Shift+Tab | Move left / right across columns |
| Enter / Shift+Enter | Move down / up |
| PgDn / PgUp or Ctrl+F / Ctrl+B | Move down / up one screenful |
| Home / End or { / } | Current section head / last item in section (press again for the previous / next section) |
| Shift+Home / Shift+End | Head of the previous / next section |
| Ctrl+Home / Ctrl+End or gg / G | Very top / bottom of the view |
| H / M / L | First / middle / last visible row on screen |
| zz | Re-center scroll so the cursor is in the middle |
| z Enter / z- | Scroll so the cursor is at the top / bottom |
| Ctrl+PgUp / Ctrl+PgDn | Cycle to the previous / next view |

Shift+Enter needs a terminal that speaks the Kitty keyboard protocol. A plain
terminal has no encoding for it: Enter is a single byte, `\r`, with nowhere to
put a modifier, so Shift+Enter arrives as a plain Enter and the cursor moves
*down*. It is the only binding in the app with this problem — Shift+Home,
Shift+End, Shift+Tab and Shift+Delete all travel as escape sequences that carry
the modifier. `k` and ↑ always move up.

### View screen — searching

| Key | Action |
|-----|--------|
| / / ? | Open forward / backward search bar |
| n / N | Repeat last search in the same / opposite direction (wraps) |

### View screen — editing

| Key | Action |
|-----|--------|
| i or F2 | Edit item text or cell value |
| o or Insert | New item below the cursor |
| O | New item above the cursor |
| x or Delete | Main column — remove item from the section's category (on a section head: remove the section). Data column — clear the item's value for that column (on the column head: remove the column) |
| Edit › Duplicate | Copy the item, placing the copy just below it |
| Item › Reposition | Walk the item up or down its section (`j`/`k` or ↑/↓; Enter keeps it, Esc puts it back) |
| Ctrl+k / Ctrl+j or Ctrl+↑ / Ctrl+↓ | Move the item up / down one row in its section (main column only) |
| X or Shift+Delete or Item › Discard | Discard item from all categories permanently |
| s / S | Sort this section now / every section |
| u or Ctrl+Z | Undo |
| Ctrl+R or Ctrl+Y | Redo |
| F3 or Edit › Choices | Assign categories (main column) / pick value (data column) |
| F4 or Item › Done | Mark item done, or clear the stamp again |
| F5 | Open note in `$EDITOR` |
| F6 | Item / section / column properties |
| F8 or View › Manager | View Manager |
| F9 or Category › Manager | Category Manager |
| Ctrl+S / Ctrl+Q / Ctrl+P | Save file / quit / print |

Saving accepts what you are typing first, so `Ctrl+S` partway through an item,
a cell value, a rename or a category you are creating in a picker writes the
text on screen rather than the value it replaced. What it will not do is
finish a dialog you have not: a half-filled Column Add stays open and
uncreated. The file is then not fully on disk, so it stays marked modified and
`Ctrl+Q` still asks. The same holds for a value it cannot accept — an
unparseable date keeps you in the field, and that counts as unsaved.

### Menus

The screen's first two rows are its header. The status line is the top one — the
file, with a `*` either side of its name while there is unsaved work, the view in
the middle, and `beeswax v0.1.0` at the right-hand end. The menu bar is the row
under it. Neither used to be there: the status line sat at the very bottom,
below the F-key bar, and the name sat at the right-hand end of the menu bar,
where one space past Help made it read as a seventh menu. Together they make the
name a label on the version rather than a stray word, and they left the F-key
bar as the only thing below the body — which was the point, that bar being on
its way out. Nothing is below the body now: it runs to the last row of the
terminal.

The bar along the top of the screen names the menus, each with its first letter
underlined, and Alt with that letter opens one straight onto its entries. The
bar stays where it is with that name highlighted, and the entries hang
underneath it in a panel, one to a line, each with the key that does the same
thing in a column on the right where there is one.

The same chord moves between menus with one already open: Alt+I from inside the
File menu shuts File and opens Item, including from inside a nested panel, which
shuts with the menu it belonged to rather than following the cursor across. An
Alt letter that names no menu leaves the open one exactly as it was — it is
swallowed rather than read as a bare letter, so Alt+W cannot choose an entry
the way a bare `w` would.

The bar is the same on every screen — File, Edit, Item, Category, View, Tools,
Help — and what changes between screens is which entries under those names can
be chosen, not which names there are. It was two bars until now: the Category
Manager carried five menus of its own, including a Return menu holding the
single entry `View F9`. A bar that changes shape underneath you is one you have
to read again each time, and Return said in a panel what F9 and Esc both do
without one. Dimming is the honest way to say an entry means nothing here, and
it is already what the panels do for everything beeswax has not written yet.

On the Category Manager the whole View menu is dim, every entry in it acting on
a view that screen is not showing, and so is the whole Item menu, every verb in
it wanting an item in the main column. Each Manager entry is dim on the screen
it opens, where its key shuts that screen instead; `Category › Reposition` is
live only in the Category Manager, which is the only screen showing the tree it
walks. File and Help hold everywhere, which is why both bars carried them before
there was one.

| Key | Action |
|-----|--------|
| Alt+*letter* | Open the menu whose underlined letter that is, or re-aim an open one at it |
| ↑ / ↓ | Up / down the open panel, stepping over entries that do nothing |
| → | Open a nested panel; where the entry has none, the next menu |
| ← | Shut a nested panel; where none is open, the previous menu |
| Enter | Choose the entry under the cursor, or open its nested panel |
| *letter* | Choose the entry in the open panel whose underlined letter it is |
| Esc | Shut the nested panel, then the menu |

`Edit` holds the generic editor verbs — Undo, Redo, Delete, Dup**l**icate,
Edit, **C**hoices, Note, Mark, Find and Propert**i**es. Nine of the ten
are verbs that already worked, and all but Duplicate name the key that does
it. They are
generic on purpose. What each one edits is whatever the cursor is on, which is
why Properties lives here rather than under Item: F6 is the section, item or
column dialog on the View screen and the category dialog in the Category
Manager, and an Item menu could only have named one of those four honestly.
Delete is the same shape, and answers to the same `x`.

**Choices** is F3, and three pickers rather than one: the Assignment Profile in
the main column, the calendar on a date column, and the list of a category's
children on any other. Which one opens is decided by the column the cursor is
in, the same way F6's four dialogs are, so it belongs here for the same reason
Properties does. The key and the entry both call one method, `App::choices_open`,
so neither can drift away from the other. It is dimmed where F3 is inert — on a
section head, on a column whose category has no children to offer, and anywhere
in the two managers, where F3 is bound to nothing. Agenda offered choices on
section heads and column heads as well; beeswax does not do that yet, and the
entry dims rather than pretending.

**Mark** is here for that reason too. It is F7's name, and the one entry in this
panel that beeswax does not do yet: Agenda marked rows so that a later command
could act on all of them at once, and it marked a category as readily as an
item, or a section head to mark every item under it. That is this menu's subject
exactly, not Item's. It is dimmed, F7 being bound to nothing.

**Duplicate** is the one entry that reads the cursor rather than just the
screen. It copies an item or a view, putting the copy straight after the
original and taking the cursor with it. It has no key yet, so its right-hand
column is empty.

What comes across depends on what was copied, and two things never do: an
identity, and a note *file*. The file reference is dropped rather than shared,
so editing one note cannot edit two things. An **item** copy also takes a fresh
Entry stamp — it was entered now, not when the original was. A **view** copy is
named "*name* copy" and stays inactive, so duplicating the view on screen does
not switch to the duplicate.

It is dimmed where a copy would have to be guessed at: on a section head and in
a column, since a second section backed by one category is not a state the rest
of the app expects, and throughout the Category Manager. Agenda never copied a
category at all — its one category ALT-F9 was Copy Conditions/Actions, which
writes a definition into a category that already exists rather than making a
node — so there is no shape to borrow, and what a beeswax category copy should
be is still open.

`Item` is Agenda's assignment model, and four of its five entries are verbs
beeswax has had all along behind keys nothing on screen advertised. **Done**
stamps the item with the time it was finished, or clears the stamp again, which
is F4. **Discard** asks before dropping the item from the file entirely, which
is `X`. **BrkAssign** breaks the item's assignment to the section head so it
leaves this section, which is `x` — and so is Edit › Delete on an item, the two
entries being deliberately one dialog. Agenda split those two the same way and
beeswax already matched it: `DEL` broke the assignment, `ALT-F4` discarded from
the file. All of them are dimmed unless the cursor is on an item in the main
column, which is what their keys require too, the View Manager and the Category
Manager included since both wear this bar. Done wants one thing besides:
somewhere to write the stamp. The verb finds the Done category by name, so a
file whose Done has been renamed or discarded has nothing to mark, and the entry
dims rather than firing and doing nothing.

Two entries have left this panel. **MakeAssign** opened the Assignment Profile,
which is F3 in the main column — the main-column half of `Edit › Choices`, and
one key named in two panels is one too many. **Undisc** was a name for taking a
discard back, which is what `Edit › Undo` does within a session; a trash that
outlives one is not a thing the file format has room for. **Alarm** is the one
still dimmed here: alarms would need something to ring them when beeswax is not
running.

**Reposition** puts the item in flight. Its row takes an ↕ for a bullet and the
status line names the keys: `j`/`k` or ↑/↓ walk
the item up and down its own section, Enter keeps it where the walk left it,
Esc puts it back where it started. There is no left or right — an item has no
level to change, which is the one way this differs from the Category Manager's
Reposition.

The whole walk is one edit. Nothing reaches the undo stack while the item is in
flight, which is what lets Esc abandon the walk: there is nothing to take back,
only an item to walk home. Enter commits it as a single undo step however many
rows it covered, and a walk that wandered off and came home again is no edit at
all. Ctrl+S mid-walk commits it first, the way it commits a half-typed item, so
what lands on disk is what the screen shows.

**Ctrl+k**/**Ctrl+j**, and **Ctrl+↑**/**Ctrl+↓**, are the same move without the
mode: one row per press, one undo step per press. They are the pair the Category
Manager and the View Manager already use to reorder whatever is under the cursor
— items were the one reorderable thing in the app without it. Both want the
cursor on an item in the main column, exactly as Reposition does, and a press
with nowhere to go is not an undo step. Ctrl+↑ and Ctrl+↓ used to fall through
to the bare arrows and move the cursor a row; they move the item now.

Order is the file's, not the view's: an item showing in two sections sits in one
place in the file, so repositioning it against another item it shares a section
with reorders both sections. Sorting does not undo the work, because the sort is
stable — a section sorted on a date category gathers the items with no such date
into a block at one end, and arranging that block by hand is the only ordering
it will ever have. Two items the sort key *can* tell apart are a different
matter: the next sort will put those back, which is what sorting is for.
Reposition is dimmed on anything but an item, and on a section showing only one.

Because the menus name them, the F-key bar at the bottom no longer did, and in
the end there was nothing left for it to say. It was two rows at the foot of
every screen, ten numbered cells across two, and it emptied a cell at a time as
the menus learned to name those keys in words: F2, F3, F5, F6 and F7 under
`Edit`, F4 under `Item`, F8 under `View`, F9 under `Category`, F1 under `Help`.
A panel entry has room to say what a key does in words, where six characters at
the bottom of the screen do not, and two places naming one key are two places to
keep in step. The dialogs it still spoke for name their own keys along their own
borders now, so the bar drew ten blanks on the three screens and two rows of
frame around nothing; it is gone, and the body runs to the last row of the
terminal. The keys are bound exactly as they were — the labels went, then their
last reader went, and the bindings never moved. A dialog's border keeps its
Edit and Choices, and Props in the two pickers that bind F6 — not in the
properties dialogs and not in the Assignment Profile, none of whose handlers
ever bound it: a Props key inside a properties dialog named the box the reader
already had open. Column Properties binds F8 and, on its head, F3, and the Add form and
the choices picker have rows of their own now rather than the one the three of
them shared, which was wrong in two of the three whichever set it named. The choices picker's own row is blank too:
the only one of the three that reaches it is the Position chooser, a fixed
Right/Left list that takes movement and Enter and Esc and nothing else, the
category tree F3 opens from the field above having a picker's row already.
A dialog's bar follows the cursor where its keys do. Section Properties had
resolved by field all along — `Choices` on Item sorting and on Filter, blank on
the head — and View Properties does now too, F2 being bound on its name and
nothing else of fifteen fields and F3 on the six that open something; on the
seven toggles and View protection the bar had said `Edit` and `Choices` at once
while binding neither, Space being what works there and the bar having no cell
for it. The Date Filter names `Help` and `Calendar` on Start and End only: both
handlers bind F1 and F3 for every field and the methods behind them refuse,
there being no date to pick on the other two rows. The filter picker goes one
finer and follows the highlighted row rather than the field, F3 opening a
category's date filter only where that category is a date one.

`Default` is F8, and it is Agenda's: *restore the highlighted setting to its
default value*, which the help file and the User's Guide both say in as many
words. It sat unbound on six bars for as long as there have been dialogs to
put it on, having been copied in with each one. The key being scoped to one
setting rather than to the box is why it could not be bound until the bar
learned to follow the field, and it is why the cell is computed rather than
written into a table: five dialogs would otherwise need a row for each class of
field, and a row can disagree with a binding. One predicate answers instead,
asked of the same state the key is dispatched on.

What has a default is what a fresh one gets — a column's width and format, the
seven date-format settings behind a date column, the position a new column
takes, a view's seven display flags and its two section-sort settings, a
category's three match settings. What has none is what the user put there: a
name, a note, a list of sections or of filter rules. Item Properties holds an
item's own text, note, dates and assignments, so it is not a settings box at
all and the label has gone from it. Agenda's companion key, `Alt-F8`
(DFLTALL), restores every setting in the box at once; nothing in beeswax binds
a modified F-key, so that one is not here. That picker had
said nothing at all, which was the first key found bound and unnamed rather
than named and unbound; its View twin, having no row of its own in the chain,
had been showing the properties row instead, and the statistics popup with it —
a popup any key dismisses, under a bar naming three keys it does not take.

Alt opens the bar from inside a dialog now, and the entries under it began dim
nearly end to end: what the menus act on is the view behind the box, and the
reader is looking at the box. The way out of that is an entry point per dialog,
and Item Properties is the first of them. `Edit` and `Choices` are live over it
and act on the dialog, following the row its own cursor is on — `Edit` on the
item's text and its note, blank on the note file, on the statistics, and on an
assignment with no editor behind it; `Choices` on every row but the Note,
opening the Assignment Profile. One predicate per verb
answers for the key, the F-key cell, the dialog's hint line and the menu entry
together, so the four cannot drift apart.

Category Properties is the second, and the one that shows the mechanism
generalising: two dispatchers, `edit_field_available` and
`choices_field_available`, answer by which box is open, so a dialog joins in
with an arm apiece. `Edit` there is live on the Note field and on the three
typed ones, and `Choices` on none of them — a typed setting waits for F2 now
rather than taking letters as the cursor arrives, the three match settings take
Space, and so does the Note. Two F-key tables and the
function that chose between them came out when those cells became computed:
F2, F3 and F8 are now three computed cells in one block, each asked of the same
state its key is dispatched on.

**A box names the keys it answers to on its own bottom border.** Section
Properties reads `F2=edit  F3=choices  ·  ENTER when done, ESC to cancel` on
its head and drops the `F2=edit` on Filter, where F2 does nothing; the Print
box names the `F2=edit` that opens its file name, which was bound from the
first and advertised nowhere; the calendar says `F6=set time`. The border is
built from `fkeys::labels_for`, which is the answer the F-key bar itself drew,
so there was never a second table to keep in step — and when that bar went,
nothing here had to be worked out again. The bar sat at the far side of the
screen from the box it described, had six characters a cell to say anything in,
and read the same whether a box was open or not; a border has room for a word and is attached to
the thing it is about.

Only the box in front names anything. `labels_for` answers for whichever box
is innermost, its chain testing the deepest state first, so a box underneath
that asked unguarded named the keys of the box on top of it — Section
Properties sat under the Date Filter reading `F1=help  F3=calendar`, neither of
which does a thing in the box behind. A border too narrow for both keeps the
keys and drops the way out: the category picker is 44 columns and reads
`F2=edit  F6=properties`, the calendar 24 and reads `F6=set time` alone. A
reader has already met ENTER and ESC; the keys are what the border is for. Too
long for its box, a title is clipped at *both* ends without a word of
complaint, which is what used to happen — `F2=edit` came off the front of the
picker and the tail off the back.

**Enter accepts a box, Esc cancels it.** Agenda promises both of every box, and
Item Properties kept neither. Enter was bound to the text editor, so Esc was
the only way out and the only way out had to accept; and the dialog carries no
copy of the assignments, so Del removed one from the item there and then, with
nothing for Esc to put back. The item's text *was* buffered and did cancel,
leaving one box keeping two different promises depending on which row the
cursor sat on. Enter now leaves the box and keeps what was done in it, F2 and
`i` being the editor's keys; Esc restores the state the box opened on, takes
the undo steps Del pushed back off the stack so a redo cannot resurrect a
cancelled removal, and puts the dirty flag back as it found it. With an editor
open Esc still closes just the editor, so it takes two to leave the box.

**A head setting answers to both F2 and F3.** Agenda gives a Head two verbs and
they are not alternatives: `Edit` renames the head, `Choices` picks which
category it *is*. beeswax had them split across two boxes that share one title
— `View > Column > Properties` from the menu opens a category picker, F6 on a
column opens a box that renames instead — and a section could not be re-pointed
at all. Both Properties boxes now carry both verbs: F3 opens the category list,
opening on the category the box already points at rather than at the top of the
list, and F2 or typing still renames. The two stay apart deliberately, since a
pick that also renamed would quietly rename a category the user only meant to
point at — so a pick re-points and leaves the name alone, and typing renames
and leaves the category alone. The picker writes into the box rather than
through to the model, which is what lets Esc still mean cancel; re-pointing a
column to or from a Date category takes its date format with it, as adding one
does. The two same-named Column Properties boxes are still two boxes.

**A typed setting waits to be asked.** Agenda does not let one take text the
moment the cursor reaches it: `Edit` opens it first. Three boxes did that
already and the rest were live on arrival, which cost more than grammar — a
live field takes every letter as text, so `j` and `k` could not navigate
wherever the cursor sat on one, the single place in these boxes where the vi
keys did not work. Two handlers carried explicit exceptions letting them past
the editor in a digits-only width; nothing is text until asked now, so both
came out rather than being extended. Enter completes a setting and Esc puts it
back, the box staying either way, and a second press reaches the box itself —
which needs the value `Edit` found, since the buffer *is* the box's copy of the
setting, so cancelling the text is a restore and not a discard. File Properties
was the last box whose Enter did not mean that: its description wrote and closed
on the first press. Its Esc already had both meanings, and restored from the
saved description — which is the value the box *opened* with, the same thing as
the value `Edit` found only for as long as a setting could be completed just
once. It keeps a `pre_edit` like every other gated setting now, so completing
the description twice and cancelling the second leaves the first. Del clears a
setting without opening it, bound on the ones that can mean something empty and
left off the three required names, whose confirms skip an empty value: clearing
one of those showed a blank setting that came back on Enter. A closed setting
has to look closed, too, so the caret these fields drew whenever the cursor was
on them gave way to the reversed value every other selected setting has always
drawn. That went in box by box and reached two of six. Category Properties and
the Column Add form picked out the whole value in both states, so an open field
looked exactly like a closed one and nothing said where the next character would
land; Print's file name and the date filter's two dates kept the parked caret in
both, so a box nobody had asked to type in looked like one already being typed
in — and an empty file name showed that caret *instead of* the default name the
row shows when the cursor is elsewhere. All six draw the one rule now, the whole
value selected and a caret once `Edit` has opened it, and the suite reads colour
in a single helper to prove it, a caret being a style and not a character.

Once the caret could be seen it was in the wrong place. `Edit` is "edit the
current contents", so it opens on the first character of them — which is what
every editor older than these boxes already did: an item, a column cell, a
category rename in the manager, View Properties' name. The typed settings each
left the caret wherever the box's opener had parked it, which was past the last
character, so eight fields across seven boxes opened at the end while the ninth
opened at the start. They open at the start now, the stored scroll going back
with them so a long value does not open scrolled to an end the caret has left.
A value meant to go altogether has `Ctrl+K` and, without opening the setting at
all, `Del`. The Customize screen held out for one commit, on the grounds that it
is a grid of colour values rather than a box of settings and a hex colour gets
replaced rather than edited; being the last editor to open at the end turned out
to be the worse thing to be, so it opens at the start too. Tab and `j`/`k` walk
the settings in every box that has settings to walk, Customize still excepted
there, being a grid rather than a list.

**One box called Column Properties, not two.** `View > Column > Properties`
opened a different dialog from F6 on a column, both titled Column Properties:
the first a cut-down form whose head could only be picked from the category
list, the second the box that renames the head category and carries the seven
date settings. Agenda has one — "Standard/Date/Numeric/Unindexed Column
Properties/Add Box", serving Add and Properties both — and under *Modify Column
Properties* it says so outright: "F10 View Column Properties … SHORTCUT
Highlight the column head and press F6 (PROPS)". beeswax's split had been
written into `menu.rs` as though it were intended, which is why it outlived
three phases of this work. The entry opens the box F6 opens now, so
`ColMode::Form` serves `Column Add` alone, `is_add` goes with the branches that
read it, and the entry names `F6` as the key that does the same thing — which
is the whole purpose of that column of the menu. Two things Agenda has that
this still does not: one box for both commands rather than an Add box beside a
Properties box, and `Link with other sections`, which has never existed in
either.

**Space opens the box behind an ellipsis.** Agenda gives an ellipsis setting
Space the way it gives a list setting F3 — "press the Spacebar to display a
secondary box". The sorting and statistics settings had it; the two Note rows
did not. What they had instead was `Choices`, opening the very editor `Edit`
opens: one key named for a list, with nothing to choose. Space opens both notes
now and F3 opens neither, which empties `Choices` out of Category Properties
altogether, nothing in that box offering a list. Item Properties keeps it on
every row but the Note, where it opens the Assignment Profile. Item statistics
and Section statistics still draw the ellipsis with nothing behind it; the
second is not even in the tab order, being drawn dim and unreachable.

**Space opens a picker as well as cycling one.** Agenda gives a list setting
both F3 and Space, and the survey found the gap narrower than the plan assumed:
the Filter setting, in both boxes that carry it, had F3 and no Space. Both
Heads had F3 alone too, and View Properties' Sections. All four take Space now,
and on a head it *opens the picker* rather than stepping — a head's choices are
a whole category tree, and walking one press at a time through it is no use to
anybody. That is not a new rule invented for the occasion: both Add forms have
always read Space that way, `col_form_space` opening the category tree on a
Head and cycling Position otherwise, so the Properties boxes follow a precedent
that was already in the file. File Properties' password went the other way and
lost F3 — it draws an ellipsis and opens a secondary box, which makes Space its
key and made F3 the same duplicate the two Note rows carried.

**Home and End reach the first and last setting.** Every picker answered them
already and no settings box did. An open text field never sees them, since
`line_edit` takes Home and End first and moves the caret, so they only ever run
on a closed setting and take no part in the F2 gate at all. Each of the twelve
boxes walks with its own backward step rather than assigning the field, which is
what keeps it right where a box hides settings: Category Properties drops three
of its eight for a Date category, View Properties hides the section sort order
while the method is None, and the two sort dialogs compute their list outright.
End is one step back from Home, so both follow the drawn settings without
restating a single rule about which those are. The walk being bounded is what
lets the two date filters keep their own promise — they can refuse to leave an
invalid date, and a bounded walk simply stays put, which is the answer they
mean.

Its `Help` went with the rest, F1 turning out to be bound in the
Date Filter dialog alone, which keeps the label. So did the Assignment
Profile's `InclCat`, a word that appeared in that one label and nowhere else in
the program, over an F7 that steps a category search when one is open — and
when one is open the search bar's own `PrevSel` says so.

Nothing is left: all three bars are ten blank cells under their numbers, and so
is the bar while a menu is open. To View went last. F8 and F9 are toggles — the
key that opens a manager closes it, and Esc does too — so a cell naming the way
out was spelling out the thing a reader reaches for anyway. The two rows are
kept because they are part of the frame every screen shares, and because a
dialog opened over one of these screens fills them again: a dialog has no menu
bar above it, so its own bar is the only thing there that names F2, F3 and F6.

On the **View Manager** the menu's entries are that screen's own: Edit renames
the selected view and Properties opens its properties dialog, which is what F2
and F6 do there. Undo, Redo, Note and Find are dimmed on that screen — the popup
swallows Ctrl+Z and Ctrl+R (undo is on bare `u` in the list), and a view has
neither a note nor a search — so the panel opens on Delete and those four refuse
their letters, rather than quietly doing the wrong thing. Mark is dimmed there
as it is everywhere.

`Help` has two entries. **Context** is F1's name, Agenda's context-sensitive
help, and is dimmed: beeswax has no help text to show yet, and F1 is bound to
nothing outside the two date-filter dialogs, which answer it with a help popup of
their own. `Help › About beeswax` says what beeswax is, where its website and
repository are, and which version is running — the line to quote in a bug
report. Any key closes it.

The underlined letter is usually the first one, but it does not have to be:
File's last entry is E**x**it beeswax with the `x` underlined, as a File menu
has spelled that since DOS, and `x` is what chooses it. `e` chooses nothing.
Propert**i**es answers to its `i` for the same reason: Print has the P,
as a File menu always gives it to Print. Every other Properties takes that same
`i`, so the letter means one thing wherever it appears — Edit's, View's, the
Category menu's and the one under View › Column. The last two held the P until
someone went looking: File had given its P away and the rest had followed,
and those two were simply missed.

Nothing carries an ellipsis any more. Four entries had one, and several that
open a box just as squarely had not — Customize, both Adds, and View's and
Column's Properties — so the mark said nothing about which entries open a box; they all come off until there is a rule worth applying
evenly. `View › Column` says Remove rather than Delete now — the word Agenda
indexes for columns and sections alike, and the one `View › Section` was
already using. It asks before it removes, which it did not while it was called
Delete: `x` on the same column head has always asked, and so has
`View › Section › Remove`, so the entry was the odd one out and the word
Delete was the only thing excusing it. The entry asks from any row, where `x`
is held to a section head — on an item row `x` clears that cell instead, and
one key cannot carry both meanings, while an entry that names the column it
acts on has nothing to be told apart from. That wanted the `R` which Column had given Reposition, so
Re**p**osition takes its `p` instead, in Item and Category as well as Column:
picking only Column's would have left one label answering to `R` in two panels
and `p` in a third, which is the fault above over again. File's Print keeps its
own `p`, which is no conflict — a letter has to be unique within a panel, not
across the bar, and `A`, `C`, `D`, `E`, `M`, `R` and `S` have each named more
than one thing all along. Edit's Dup**l**icate gave the `p` up anyway: two
claims on a letter are fine, but a third is a collision waiting for whichever
entry is added next, and nothing but Tools › Launch wants an `l`. A panel's
letters may be `h`, `j`, `k` or `l` freely — the bar's may not, that being
where one would swallow a quick add. Hel**p** is opened
by its `p`, because `h` adds a column — see below — and because `e` went to the
Edit menu, which wants it far more; `p` came free when Print moved into File.

Letters are mnemonics in a panel, not vi motions: `j` picks nothing unless an
entry answers to it, and only the arrows walk the entries. Entries that are not
implemented yet are dimmed, refuse Enter and do not answer to their letter
either — the Category menu is three Noops between the Manager that heads it and
the Reposition that ends it, and five of Tools' six entries name things beeswax
does not do, so the bar names more than the app does.

No menu is opened by `h`, `j`, `k` or `l`, which is what keeps the menu chords
and the quick adds below from colliding: the letter is tried against the menu
names first, and the quick adds have what is left. Three unit tests in
`src/menu.rs` hold the tables to all of this — one that no two entries of a bar
or panel answer to the same letter, since those letters are how an open panel is
picked from; one that every entry named Properties is picked by its `i`, which
is the only thing that can hold a *dimmed* entry to the rule, no key reaching
one to be checked by anything else; and one that no menu is opened by `h`, `j`,
`k` or `l`. The last exists because the Help menu was briefly named in a way
that took `h` from the left-column quick add, which nothing on screen said.

F10 opened the menu until the bar moved to the top of the screen. It is unbound
now — the bar is already there, so a key whose only job was to raise it has
nothing left to do.

### Alt commands (View screen)

Bare `o`/`O` create an item; Alt lifts the same verb to the structure holding
the items. Alt plus a direction adds on that side, Ctrl plus a direction moves.

| Key | Action |
|-----|--------|
| Alt+j / Alt+k or Alt+↓ / Alt+↑ | New section below / above |
| Alt+h / Alt+l or Alt+← / Alt+→ | New column to the left / right |
| Ctrl+h / Ctrl+l or Ctrl+← / Ctrl+→ | Move the current column left / right, across the main section |

All four are quick adds: a category picker opens, and the section or column
appears as soon as you choose a category — no Insert, Width, Position or
Format fields to confirm. Esc backs out without adding anything.

The full forms are on Alt+V › Section › Add and Alt+V › Column › Add when you
want those fields.

Columns sit either side of the main section, and moving one far enough carries
it across: the leftmost column on the right-hand side moves left onto the
left-hand side, and the rightmost on the left-hand side moves right. A column
only stops when it reaches the outer edge of the row, not at the main section.

**Reposition** — Alt+V › Column › Reposition, the third of the three modes of
that name — is the same move without the Ctrl: `h`/`l` or ←/→ walk the column
across the row for as long as you stay in it. Enter keeps it where the walk
left it, Esc puts it back where it started. Worth it when a column has several
places to travel; `Ctrl+h`/`Ctrl+l` is quicker for one step.

While it lasts, the column in flight wears a ↔ at the head of its header cell,
on every section-head row the header appears on — ↔ to the item's ↕, because a
column moves left and right where an item moves up and down. The mark costs the
first cell of the header name, since a column has no indicator of its own to
stand down; a column too narrow for both shows the mark and as much of the name
as will fit. The status line names the keys, as in the other two modes.

The whole walk is one edit, as the other two are: Enter commits it as a single
undo step however far the column travelled, including across the main section,
and a walk that ends in the layout it started in is no edit at all. Ctrl+S
mid-walk commits it first. Undo is simply out of reach inside this mode — the
keys are bare, so the chord is swallowed — which is why it needs no equivalent
of the Category Manager's guard against undoing out from under a walk.

**Ctrl+h**/**Ctrl+l** were not undoable at all until this went in. They never
recorded a step, so a `u` pressed to take a column move back reached straight
past it to the column's creation and deleted the column instead. Each press is
now its own undo step, crossing the main section included.

### Lists and pickers

Every scrolling list — Category Manager, View Manager, the F3 pickers, Quick
Add, Section Select, and the sort and filter dialogs — takes the same keys:

| Key | Action |
|-----|--------|
| ↑ / ↓ or k / j | Move up / down |
| PgUp / PgDn or Ctrl+B / Ctrl+F | Page up / down |
| Home / End or gg / G | First / last entry |
| H / M / L | Top / middle / bottom of the visible window |
| / | Search within the list |
| i / o / x / u | Rename / create / delete / undo, where the list supports it |
| Enter / Esc | Confirm / cancel |

A page is one window — whatever the list is showing at that moment, not a fixed
number of rows — so it is shorter in a short terminal and the same in every
list. PgDn and Ctrl+F are the same key, as are PgUp and Ctrl+B.

Enter means *confirm* in a dialog or a picker, where there is something to
confirm. On the two full screens in that list there is not, so Enter moves
instead: in the Category Manager Enter and Shift+Enter go down and up, the same
as on the View screen, and in the View Manager Enter switches to the selected
view.

Where a field offers a fixed list of options — the Column Add dialog's
Position, Section Add's Insert, the format and date fields in Column
Properties, the three match settings in Category Properties, every field in
the Item Sorting dialog — Space steps it to the next option and wraps at the
end. Where the "options" are the whole category
tree instead of a short list, Space opens that field's picker, the same as F3.
Space is inert on a digits-only field such as Width.

In dialogs, `h`/`j`/`k`/`l` are twins of the four arrow keys — the same field
or list navigation, no separate bindings to learn. The exception is a live text
field that takes letters, where letters are text. The Category Manager's name
fields and Column Properties' head field go live as soon as the field is
reached, so vi keys type there; the View Properties and File Properties name
and description fields need F2 or `i` first, and take vi navigation until then.
A digits-only field such as Width is not an exception — a letter is never text
there, so `j` / `k` navigate out of it as they would anywhere else.

An open menu panel (letters are mnemonics) and the colour hex field (letters
are digits) have no vi keys.

### Calendar

The Calendar is the column date picker and the Start and End fields of either
Date Filter dialog. It has two axes rather than one ladder of four: **vertical
runs down the calendar as drawn — a row of the grid, then a page of it — and
horizontal runs along it — a day, then the same date a year away.** So the four
units do not climb in order across the four pairs, and are not meant to. The
pairing is Agenda's, from the SCROLLING KEYS table of its pop-up calendar.

| Key | Step |
|-----|------|
| `h` / `l`, Left / Right | A day back / forward |
| `k` / `j`, Up / Down | A week back / forward |
| `K` / `J`, Shift+Up / Shift+Down, PgUp / PgDn | A month back / forward |
| `H` / `L`, Shift+Left / Shift+Right | A year back / forward |
| Home / End | First / last day of the month on show |
| `t` | Today |
| F6 | Set the time (column picker only) |
| Enter / Esc | Accept the date / cancel |

The month and year steps keep the day where it is, clamping it into the month
they land in: 31 January plus a month is 28 February, and 29 February plus a
year is 28 February. That is what Agenda means by "current day in the next
month" and "current day and month in the next year".

The last three are jumps rather than steps. Home and End are Agenda's own,
from the scrolling keys its pop-up calendar documents, and beeswax had
neither; they move within the month on show rather than back to today's month.
`t` is not Agenda's — its calendar has no key for the current day, the nearest
thing being Alt-C, which opens a fresh calendar on today from anywhere and is
beeswax's Category menu. All three are bare only, so a chord cannot move the
date by a route nothing names. Shift+Home and Shift+End were tabled for the
first and last day of the year and abandoned: Agenda has no year jump, and
Shift here means the larger step of a key rather than a jump of its own.

Otherwise that table is the whole of it. `<` and `>` are not calendar keys,
and neither is Ctrl in any spelling. The month and the year sat on `Ctrl+h`/`Ctrl+l`
and `Ctrl+k`/`Ctrl+j` until the Shift tier took them, which settled three
things at once. Two were faults rather than untidiness: `Ctrl+h` is Backspace
and `Ctrl+j` is the LF some terminals send for Enter, so Backspace stepped the
month back and Enter stepped the year forward instead of accepting the date.
The third is that `Ctrl+h`/`Ctrl+l` and `Ctrl+k`/`Ctrl+j` already move
structure, so the box was a sixth meaning for chords Ctrl carried five of.
Ctrl+PgUp/PgDn is not a calendar key either — it cycles views, and an open
calendar swallows it rather than letting the view behind the dialog change
underneath you.

PgUp and PgDn came back with the month in the same change. They had been
dropped as second spellings of what Ctrl already had; by the manual they were
the first spelling and the chord was the invention. Agenda pages the month on
PGUP/PGDN and steps the year on CTRL-←/→, the one calendar chord its help file
names — and beeswax had those two inverted, month on the horizontal chord,
until this went in.

**A date can be typed as well as picked.** F2 opens a date cell and the text is
read when Enter closes it, so the calendar is one way in rather than the only
one. What is accepted, in the order it is tried:

| What you type | Example | Means |
|---|---|---|
| ISO date or date-time | `2026-12-25` | exactly that |
| A word | `today`, `now`, `tomorrow`, `tmrw`, `yesterday`, `yday` | the day it names |
| A weekday | `friday`, `fri`, `next friday`, `last tues` | the next such day, including today; `next` forces a future one, `last` a past one |
| A count and a unit | `3 days`, `2 weeks`, `a month`, `2 yrs` | that far from today |
| A token | `t+1`, `w-2`, `m+5`, `y-1`, `mb`, `me-1` | see below |
| A written date | `12/25/26`, `12.25.26`, `12-25` | field order follows the column's date format |
| A time | `3pm`, `1430` | today at that time |
| A date and a time | `12/25/26 3pm`, `t+1 3pm` | both |

**Tokens** are an anchor letter and a signed offset, for dates reached by
counting rather than by name:

| Token | Means | Example | From Sunday 27 Dec 2026 |
|---|---|---|---|
| `t` | today, stepped in days | `t`, `t+1`, `t-7` | 27 Dec, 28 Dec, 20 Dec |
| `w` | stepped in weeks | `w+2`, `w-1` | 10 Jan, 20 Dec |
| `m` | stepped in months | `m+5`, `m-3` | 27 May, 27 Sep |
| `y` | stepped in years | `y+1`, `y-1` | 27 Dec 2027, 27 Dec 2025 |
| `mb` | the 1st of the month | `mb`, `mb-1`, `mb+1` | 1 Dec, 1 Nov, 1 Jan |
| `me` | the last day of the month | `me`, `me-1` | 31 Dec, 30 Nov |

`t` is the same letter the calendar uses for today, so it means the same thing
whichever way you reach the date. `t`, `mb` and `me` stand alone; `w`, `m` and
`y` need an offset, there being no reason to write `w` for today when `t` says
it, and four spellings of one date being worse than one. The sign is required —
`t7` is not an offset but seven o'clock, and `+7d` is seven o'clock too, that
spelling belonging to the date filter rather than here. `mb` and `me` step whole
months from the first of the month, so neither picks up the day-clamping the
others have: `mb+1` from the 31st is the 1st, not the 28th walked back.

**Nothing typed into a cell stays relative.** Every one of these resolves to a
fixed date and time the moment Enter closes the cell — `3 days` is a shorthand
for a date, not a standing relationship, and it will not move tomorrow.

Dates that keep moving exist only in a date filter's Start and End, which are
parsed separately and keep what they recognise as a *bound*, re-resolved every
time the filter runs:

| Bound | Typed as |
|---|---|
| Today, yesterday, tomorrow | `today`, `now`, `yesterday`, `yday`, `tomorrow`, `tmrw` |
| A weekday | `monday`…`sunday`, `mon`, `tues`, `fri` — that day in the ISO week containing today, so it can be in the past |
| A signed offset | `+7d`, `-3w`, `+1m`, `-1y` |
| The same offset, as a token | `t`, `t+1`, `w-2`, `m+5`, `y-1` |

The tokens are the offsets under the spellings the cells already use, so the
two places share one vocabulary: `t+1` is `+1d`, `w-2` is `-2w`, and `t` alone
is `today`. Which is also why a bound canonicalises when the dialog reopens —
type `t+1` and the field reads back `+1d` — the way `now` has always come back
as `today` and `tues` as `tuesday`.

`mb` and `me` are the exception and stay frozen in a filter. A floating
month-edge bound would mean two new variants in an enum the save file carries,
and the four that cost nothing were worth having without it.

Anything a bound's parser does not recognise falls through to the cell parser
and freezes, so `3 days`, `next friday`, `mb` and a written date are all fixed
dates in a filter too. The same text can therefore mean two things in the two
places: in a cell `t+1` is 29 December 2026 for good, and in a bound it is
tomorrow, whenever you next look. That split is the one `today` has always had.

Input the parser cannot read clears the cell rather than being refused. On an
`Entry` column that reads as a reset instead, since Entry stamps itself with the
current time whenever its value is absent.

The category pickers — the quick adds, and F3 on the Section Add form —
manage categories in place: `/` searches (F7 / F8 step through the matches), Insert
adds, F2 renames, Delete discards, and F6 opens category properties. Esc there
closes the picker and returns to the dialog rather than cancelling it. Delete
is refused for a protected category, and for the current section's head
category, since removing it would pull the view out from under the cursor.

## Configuration

Config file location:

| Platform | Path |
|----------|------|
| Linux / macOS | `~/.config/beeswax/config.toml` |
| Windows | `%APPDATA%\beeswax\config.toml` |

The directory is created automatically on first run if it does not exist. All settings are optional; omit any line to keep the default.

```toml
# Color scheme (see below)
colorscheme = "AgendaColor"
```

An annotated example with all options is in [`config.example.toml`](config.example.toml).

### Color schemes

| Name | Description |
|------|-------------|
| `AgendaMono` | Terminal default colors with reverse-video highlights |
| `AgendaColor` | Cyan body, blue bars, red selection — classic Lotus Agenda look |
| `GruvboxDark` | Gruvbox dark — warm cream on charcoal, teal selection |
| `GruvboxLight` | Gruvbox light — dark warm text on cream, teal selection |
| `SolarizedDark` | Solarized dark palette |
| `SolarizedLight` | Solarized light palette |
| `Dracula` | Dracula — purple-gray background, purple selection, cyan sections |
| `Custom` | User-defined hex colors (see below) |

### Custom color scheme

Set `colorscheme = "Custom"` then define any subset of the following in a `[custom_theme]` section. Omitted fields fall back to the Agenda Mono (terminal reverse-video) theme. All values are `"#rrggbb"` hex strings.

The easiest way to build a custom theme is to open Alt+T → Customize, navigate to any built-in scheme, then move into the Color Settings area and edit individual fields — beeswax automatically copies the base theme into Custom on the first edit.

```toml
colorscheme = "Custom"

[custom_theme]
# Menu bar and status line
bar_fg              = "#839496"
bar_bg              = "#073642"

# Selected field / edit cursor
selected_item_fg    = "#002b36"
selected_item_bg    = "#839496"

# Selected row in the view body
view_selected_fg    = "#002b36"
view_selected_bg    = "#5e6e73"

# Modal dialog content
dialog_item         = "#839496"   # dialog body text
dialog_bg           = "#073642"   # dialog background
dialog_border_fg    = "#268bd2"
dialog_border_bg    = "#073642"
dialog_label        = "#586e75"   # unselected field label
dialog_label_sel_fg = "#2aa198"   # selected field label

# View body
view_bg             = "#002b36"   # view background
view_item           = "#839496"   # item text
view_col_entry      = "#839496"   # column value text
view_col_head       = "#2aa198"   # column header
view_sec_head       = "#2aa198"   # section header
view_head_bg        = "#002b36"   # section/column header line background
```

## File format

Beeswax files use the `.bwx` extension. The format is a short binary header followed by either plain JSON or AES-256-GCM encrypted JSON:

```
BWX\0  — 4-byte magic
u32 LE — format version
u8     — 0 = plain, 1 = encrypted
[plain JSON]  or  [32-byte salt | 12-byte nonce | ciphertext]
```

Encryption uses Argon2id to derive a 256-bit key from the password and a random salt.

## Screens

### View screen (default)

The main working area. Items are displayed under their section heads. Each view can have additional data columns to the left or the right of the main item text.

#### Columns belong to sections

Agenda gives every section its own columns. A column added **in all sections**
appears in each of them, and the copies are *linked* — "Agenda treats linked
columns as a unit, so the changes you make to one of them (such as width,
formatting, column head) are automatically made to all of them." A column added
**in the current section** appears in one. Column Properties can unlink an
existing column, after which its width, format and head go their own way; that
is how Agenda's manual says to change a width in just one section.

beeswax follows that shape. Each section owns its `Column`s — its own width,
format and head — and each carries a `linked` flag. The group an edit travels
to is worked out from the head and the flag every time it is needed, exactly as
the manual describes it: there is no group object and no stored relation. Two
columns added separately are a unit if their heads match and both say yes, and
one that is unlinked and later re-linked rejoins the unit it left.

The alternative, one `Column` per view with sections naming ids, was built
first and then replaced. Under it "linked" would have meant "is the same
column", which makes a linked edit free but makes unlinking a split of the id
and re-linking a merge — and leaves two columns that happen to share a head
unable to join at all. Owning the columns inverts the cost: unlinking is a
flag, and it is the linked edit that has to be carried out to the group, by
`propagate_linked`.

A file written before any of this keeps its one list in `View::columns`; it is
moved down into the sections on load, every copy linked, and the view's list
emptied — which is what that list always meant.

#### Insert in

The Column Add box carries Agenda's `Insert in`, below Width and above
Position, as the manual orders it:

| Setting | Effect |
|---|---|
| `All sections` | In every section of the view. The default. |
| `Current section` | Only in the highlighted one. |

Space turns it over, F3 opens the same two-entry Choices list that Position
uses, and F8 restores the default. It follows the cursor, so "current" means
whichever section the cursor is in when the box is confirmed, head row or item
row alike.

A column added to one section is still **linked**. The two settings are not
alternatives, which is easy to miss: `Insert in` says where the column appears
now, `linked` says whether later edits travel. A lone linked column is a group
of one, and that is what lets a column added to another section later join it —
the group being derived from the head rather than stored is the whole reason
this works without bookkeeping.

**Sections stop lining up.** This is the first setting that lets two sections
show different columns, so it is also where a view stops being a grid: a
section with fewer columns gets a wider item column, its text wraps in
different places, and its column heads start somewhere else across the screen.
That is Agenda's behaviour and the visible cost of the feature.

#### What a linked edit carries, and what it does not

A linked edit carries the column's **width, format, head and name**. It does
not carry **position**: repositioning a column, or crossing it past the item
column, moves it in the cursor's section only, even when it is linked.

That is Agenda's behaviour, verified in the program rather than read out of
the manual — the help file's list of what propagates ("width, formatting,
column head") is illustrative and says nothing about order. It also makes
sense on reflection: position is not a property of the column at all, but of
the section's list, so there is nothing to propagate. The practical effect is
that a reposition is one of the ways two sections stop agreeing, alongside
`Insert in: Current section`.

#### Where an `All sections` add puts the column

`Insert in: All sections` places the new column **beside the same-headed
column** in each section, not at the index the cursor's section gave. The two
are the same thing while every section holds the same list; once the lists can
differ, an index names a different neighbour in each.

The new column also lands on the same **side** of the item column everywhere,
and each section keeps its own left/right split rather than being handed the
cursor section's `left_count`. Assigning that count was a live bug of the same
shape as the reposition one above: adding a column on the right in a section
that had a left column would drag another section's columns across its item
text.

Agenda is silent on both — it defines `Position` only as "to the right/left of
the highlight", and the highlight exists in one section — so both were settled
by testing the real program. A view holding `Shared` in one section and
`Only2 Shared` in another, with the head deliberately at a different index in
each, put a column added right of `Shared` right of `Shared` in both.

The side is carried only as far as the head is. When a section has not got the
head at all, there is nothing to sit beside, so the column goes against the
item column **on its right** and that section's split is left alone. Agenda
again: a view with `When Done | item | Entry` in one section and no left-hand
column in the other put a column added beside `When` at `| item | Done Entry`
in the second. Reading it as "the side always carries" instead put the column
on that section's left, pushing one of its columns across the item text —
a section the user had never touched.

#### A row move carries the column slot, counted from the right

`col_cursor` is a single number over a banded space: `0` is the item column,
`1 ..= left_count` the left band, and `left_count+1 ..= n` the right band. A row
move does not carry that number. It carries the **visual slot counted from the
right edge**, with the item column as one of the slots:

```
slot      3       2       1        0
sec 1   When    Done    item    Entry
sec 2      -    item    Done    Entry
```

Moving down from `Done` lands on the item column, and from the item column onto
`Done`. Counting from the left would give the opposite. This is Agenda's, and
was tested there rather than reasoned about — and note that the two counts agree
whenever the sections are equally wide, which is exactly why a first test built
from two equal-width sections could not tell them apart.

A slot further left than a section reaches clamps to its leftmost, so two of
section 1's slots collapse onto section 2's item column. The slot is therefore
**remembered rather than recomputed**: moving down from `When` shows the item
column, and moving back up returns to `When`, not to `Done`. Only a deliberate
move — an arrow key, an add, a delete — rewrites what is wanted, which is why
stepping sideways first and then back up lands on `Done` instead. That is the
ragged-line problem, and Agenda solves it the way a text editor solves it, with
a goal position; `col_goal` is that goal and `set_col_cursor` is what rewrites
it.

#### `Link with other sections`

On Column Properties, between Width and Format, where the manual puts it.
`Insert in` and `Position` occupy that gap on the Add box and are absent here:
Agenda marks the first two "(Only for Column Add)" and this one "(Only for
Column Properties)", and beeswax now matches on both counts.

`Yes` is the default, and what a new column is. `No` unlinks the column in the
section it is in, so its width, format and head go their own way there. Space
and either arrow turn it over; F8 puts `Yes` back. **F3 should open a Choices
window offering Yes / No** — it does not yet. An earlier note here said Agenda
gives these settings no Choices list; that was wrong. It offers one on every
setting in this box.

The flag and both ends of its effect were already in the model — this is the
setting that makes them reachable. `propagate_linked` reads it at both ends, so
an unlinked column is not reached by an edit elsewhere and nothing travels out
of one; the flag is written before propagation runs, so unlinking and editing
in the same confirm does not let that last edit escape. Remove carries Agenda's
exception too — "if the column in a section is unlinked, it won't be removed
either" — so removing a linked column takes its group and leaves the unlinked
one standing, and removing the unlinked one takes only it.

Until this existed every column was linked, so none of those paths could be
reached, let alone shown to work.

#### The box's layout

Matched to screenshots of the real Column Properties box, Standard and Date.
Agenda pairs its settings **two to a row** — `Column head` with
`Category type`, `Width` with `Link with other sections` — and right-aligns
the second label of each pair on its colon so the two values begin together.
A Date column then gets a rule, a centred `Date Column Properties / (Global
defaults)` heading, four setting rows laid out as two columns, and a centred
`Formatted Sample`.

beeswax had drawn all of this as a flat top-to-bottom list, with the date
block's two columns spaced by hand-counted runs of blanks that lined up none
of the four. Every column is now computed from one set of constants, so a
label or value changing length cannot pull a row out of true.

Two differences in the screenshots are **content, not layout, and are still
open**:

* Agenda shows the date format as the bare code, `MMDDYY`, because the
  separator is its own setting. beeswax shows `MM/DD/YY`, which contradicts
  that setting whenever the separator is not `/`.
* Agenda's `Display date and/or time` offers `Date only`, `Time Date` and
  `Date Time` — date alone, time before date, date before time. beeswax
  offers `Date`, `Time` and `Date and time`, so it has a time-only option
  Agenda has not and lacks Agenda's time-before-date one. That is a model
  difference, not a label one.

#### What each setting's F3 Choices list offers

Surveyed in the real program on 2026-12-29 and confirmed against the help
file, which carries a worked example for every entry.

| Setting | Choices, in Agenda's order | |
| --- | --- | --- |
| `Link with other sections` | Yes, No | done |
| `Show day of week` | No, Yes | done |
| `Clock` | 24 hr, 12 hr | done |
| `Show am/pm` | Yes, No — **shown only when Clock is 12 hr** | done |
| `Date separator` | `/` `-` `.` `,` space `:`, and beeswax's `(none)` | done |
| `Display date and/or time` | Date only, Date time, Time date, Time only, and beeswax's `Custom` | done |
| `Time separator` | `:` (`1:30`), `hm` (`1h30m`), and beeswax's `.` and `(none)` | done |
| `Date format` | the twenty codes below | done |

F3 opens the list; Up and Down walk it; ENTER or Space takes the entry under
the cursor; Esc, or F3 again, leaves the setting alone. It opens on the entry
the setting is already on. On the head F3 still means the category picker,
which chooses a category rather than a value.

The list writes into the box's own copy of the setting, not into the column:
this box is buffered, so ENTER on the *box* is what reaches the column and Esc
on it throws the whole edit away. Where the model cannot yet say what Agenda
says, F3 stays silent rather than opening an empty box.

`Show am/pm` is the one setting that comes and goes. The manual's "(Only if
Clock set to 12 hr)" is taken at its word: on a 24 hr clock it is not drawn,
and the field walk steps over it in both directions rather than stopping on a
setting that is not there.

A `Date separator` of a space is listed as `(space)`, and the added
no-separator option as `(none)`. Agenda's own list shows its six bare, but a
row drawn as one blank character — or as none at all — is a row with nothing
in it, so both are spelt out. Worth checking the `(space)` wording against
the real program.

The twenty date codes, with the help file's own examples for 30 Nov 1990.
The date separator is what falls between the elements, so these are shown
with the default `/`:

| Code | Example | Code | Example |
| --- | --- | --- | --- |
| `MMDDYY` | 11/30/90 | `MMMDDYYYY` | Nov/30/1990 |
| `MMDDYYYY` | 11/30/1990 | `DDMMM` | 30/Nov |
| `DDMMYY` | 30/11/90 | `DDMMMYY` | 30/Nov/90 |
| `DDMMYYYY` | 30/11/1990 | `DDMMMYYYY` | 30/Nov/1990 |
| `YYMMDD` | 90/11/30 | `<Day>#` | 334 |
| `YYYYMMDD` | 1990/11/30 | `Day#` | Day 334 |
| `YYDDMM` | 90/30/11 | `<Week>#` | 47 |
| `YYYYDDMM` | 1990/30/11 | `Week#` | Week 47 |
| `MMMDD` | Nov/30 | `Relative` | next Fri |
| `MMMDDYY` | Nov/30/90 | `Relative#` | 7 days |

So the last six are not date layouts at all: two render the day of the year,
two the week of the year, and two a date relative to today, bare or labelled.

#### What the heading's parenthetical means

`Date Column Properties / (Global defaults)` is a live indicator, not a
caption. It reads `(Local settings)` as soon as any setting in the block
differs from the file's defaults, and F8 puts the defaults back. **Done** —
the block is compared against the file's defaults whenever the box is drawn.

Those defaults are the file's own, which is what makes the heading mean
anything. They were `DateFmt::default()` at first, a constant nothing could
change, so the indicator worked but reported against a fixed point; see
[Global date settings](#global-date-settings) below for where they live now.

#### Global date settings

Space on **File Properties > Global date settings** opens them. The manual is
explicit about where they live — *"To select default date settings: F10 File
Properties."*

The box holds the same seven settings a Date column has, drawn the same way
and off the same tables, because they *are* the same settings. That is the
point of them: a column's block is measured against this one.

They do four things:

* a new Date column starts from them rather than from the compiled-in values;
* a column matching them reads `(Global defaults)`, and one that does not
  reads `(Local settings)`;
* **F8** in a *column* now puts back the *file's* value, where before it
  could only put back the compiled-in one;
* they are saved with the file, as `date_defaults` in the `.bwx`, serde-
  defaulted so files written before they existed still load — and such a file
  gets `DateFmt::default()`, which is what its columns were already being
  drawn with.

**F8** inside that box means something different, and has to: it puts back
what a *new file* would have. There is no outer default for the outermost
defaults to fall back on.

#### The box's other fourteen rows

The middle box is back, as agreed when the rest of its rows arrived, and the
seven display settings now sit behind a `Display format` row of their own.
**File Properties > Global date settings** holds fifteen rows:

| Row | What it offers |
|---|---|
| `Display format` | a box: the seven a Date column also carries |
| `Input format` | a box: `Number order`, `Input date separator`, `Input clock` |
| `Morning`, `Afternoon`, `Evening` | a typed time — `9:15am` |
| `Beginning of week`, `End of week` | Sun … Sat |
| `First quarter`, `Beginning of year`, `End of year` | a typed month and day — `Jun 1` |
| `Month alone means` | First day / Last day / Nth day |
| `Day #` | 1–31, **only while `Month alone means` is `Nth day`** |
| `Process done items` | No action / Discard / Export to done file |
| `When` | Immediately / When file is closed / End of day, **only while an action is set** |
| `Done file` | a typed file name |

The two conditional rows work as `Show am/pm` does on the column box, and
leave blank space rather than closing up, so nothing shifts under the cursor.

#### What these settings actually do

Three of them changed behaviour rather than only being stored:

* **`Input format`** governs how a typed date is read. This was a real gap,
  not just a missing setting: the parser used to guess the typing order from
  the *display* code, and of the twenty codes only `DDMMYY` was read
  day-first — so a file showing `DDMMYYYY` or `YYYYMMDD` still had to be
  typed into month-first. Agenda keeps the two apart on purpose, because how
  a date is written down and how it is read back are different questions.
  All six of the manual's orders now work, and the file's separator is tried
  first without shutting the others out.
* **`Morning` / `Afternoon` / `Evening`** resolve those words when typed into
  a date, on today or on a date given with them — `3/4/26 evening`.
* **`Month alone means`** resolves a bare month name. `Last day` follows the
  year, so February lands on the 28th or 29th, and an `Nth day` past a short
  month's end lands on its last day.

Agenda also steps the three times with SPACEBAR and the grey +/- keys, hour
and minute apart. beeswax takes the value typed whole, which the manual
offers too — *"Or simply type the entire time yourself"*.

A typed setting is read whole or left alone. `parse_time_str` is forgiving on
purpose, because it reads a time out of a date *value* where a tail it does
not understand is someone's own wording — which made it read `9:15amX` as
9:00, the malformed minute falling back to zero. A setting cannot afford a
guess, so these go through a strict reading that rejects `9:15amX`, `25:00`,
`9:99` and `9:` and keeps what was there.

#### Three that are stored but do not act yet

* **`Beginning of week` / `End of week`** do not move `<Week>#`. They could
  only do so on top of a numbering that is *itself* a guess — see the week
  note below — and the manual gives no example tying the week's start to the
  week number, so wiring one would compound two guesses rather than settle
  either. They are stored and settable; what they should do wants checking
  against the real program first.
* **`First quarter` / `Beginning of year` / `End of year`** have nothing to
  act on: none of the twenty date codes shows a quarter, and `<Week>#` and
  `<Day>#` count from January rather than from a fiscal start.
* **`Process done items` / `When` / `Done file`** need a trash and
  structured-text export that beeswax has not got. The settings are kept so
  the box is whole and the preference survives; nothing reads them.

#### The three the model could not say

Each of these needed the model widened before its Choices list could exist.

* **`DateDisplay`** was `Date, Time, DateTime`. Agenda has four, and the
  missing one is `Time date` — the time *before* the date, `12:15pm
  11/30/90`. Now `DateOnly, DateTime, TimeDate, TimeOnly`, with the old names
  kept as serde aliases so files written earlier still load.
* **`DateFmtCode`** was three of the twenty, and its labels baked the
  separator in (`MM/DD/YY`), contradicting the `Date separator` setting
  whenever that was not `/`. Now all twenty, spelt bare as Agenda spells
  them.
* **`time_sep`** was a `char`, which cannot hold `hm` — that is a rendering,
  not a separator. Now a `TimeSep` enum: Agenda's `:` and `hm`, and
  beeswax's `.` and `(none)`.
* **`date_sep`** followed it, for the same reason: `(none)` is the absence
  of a character, which a `char` cannot be. Now a `DateSep` enum holding
  Agenda's six and that seventh. `113090` where `MMDDYY` would give
  `11/30/90`.

The twenty are pinned by a unit test against the help file's own worked
examples, all eighteen fixed ones; the two relative codes are told against
today and are checked separately.

**Existing `.bwx` files still load.** `DateDisplay`'s rename is covered by
serde aliases. The two separators needed more, since a char cannot be read
back as an enum: each has an untagged compatibility shim that accepts either
spelling, so an old `'.'` comes back as `Period` or `Dot` and an unrecognised
char as the default.

### `Custom`: a pattern of one's own

**It is a fifth answer to `Display date and/or time`, not a twenty-first
date code.** That setting is the one that says what the cell holds, and a
pattern says all of it — so that is where it belongs. The box reads top to
bottom:

```
1  Display date and/or time
2  Show day of week   |  Clock
3  Date format        |  Show am/pm
4  Date separator     |  Time separator
```

On row 1, `Custom` hides everything *below* it — rows 2–4 collapse together,
the same mechanism that already takes `Show am/pm` off a 24-hour clock. Under
`Date format` on row 3 it would have had to override the setting *above* it,
which reads as a bug rather than a rule. `Show day of week` goes too: it is
not a separator, but the pattern's `EEE` says it, and two ways to ask for one
thing is one too many.

```
 Display date and/or time:  Custom
 Pattern:                   yyyy-MM-dd h:mm a

                        Formatted Sample
                        2026-03-04 3:16 pm
```

The Formatted Sample stays, because it is the only live check that a pattern
says what was meant.

#### The grammar is Unicode CLDR's

CLDR is the Unicode Consortium's Common Locale Data Repository; the pattern
syntax itself is specified in UTS #35 (the Locale Data Markup Language), in
its Date Field Symbol Table. The letter convention is older than CLDR — it
comes from Java's `SimpleDateFormat` in 1997, by way of Taligent, whose work
also became IBM's ICU. It is what ICU uses, what Java's `DateTimeFormatter`
uses, and what JS libraries such as date-fns and Luxon follow, so it is the
spelling most people have already met.

(Not JavaScript's built-in `Intl.DateTimeFormat`, which takes an options
object rather than a pattern. It draws on CLDR *data* but never exposes this
syntax.)

| | | | |
|---|---|---|---|
| `yyyy` `yy` | year | `HH` `H` | hour, 0–23 |
| `MMM` `MM` `M` | month — `Nov`, `11`, `11` | `hh` `h` | hour, 1–12 |
| `dd` `d` | day of the month | `mm` `m` | minute |
| `EEE` | day of the week, `Fri` | `ss` `s` | second |
| `D` | day of the year | `a` `A` | `am` / `AM` |
| `w` | week of the year | | |

**Case matters, and that is the point.** `MM` is the month and `mm` the
minute. Spreadsheet formats spell both `mm` and tell them apart by what
precedes them — the one thing about that syntax worth not copying, since it
is the rule people get wrong. Text in single quotes is kept as it stands,
`''` is a literal quote, and anything else passes through. Longer tokens
match first, so `MMM` never reads as `MM` and a stray `M`.

```
yyyy-MM-dd            1990-11-30
EEE, MMM d            Fri, Nov 30
h:mm a                2:56 pm
H'h'mm                14h56
'Week' w 'of' yyyy    Week 47 of 1990
```

A stored value keeps no seconds, so `ss` is always `00` rather than
quietly showing the minute again.

#### Typing one

The pattern is a typed setting like the head and the width: it waits for F2,
keeps its own caret, and ENTER on the *box* is what writes it to the column —
Esc on the box throws it away. DEL empties it, and an empty pattern falls
back to `yyyy-MM-dd h:mm a` on confirm rather than rendering every value in
the column as nothing at all. Picking `Custom...` again keeps whatever
pattern is already there.

A column on a pattern always reads `(Local settings)`: no global default is
a pattern.

#### `hm` takes a space before am/pm

`5h29m pm`, not `5h29mpm`. The help file shows `hm`...1h30m and lists `Show
am/pm` separately, never the two together, so beeswax first composed them
literally the way the other separators do — and the result read as one word.
`hm` is the only separator that takes the space; `:` `.` and `(none)` still
run straight on, giving `2:56pm`, `2.56pm`, `256pm`. With am/pm off there is
nothing to separate, so no trailing space is left behind.

#### One reading that is a guess, not a finding

* **Week numbering.** The one worked example is 30 Nov 1990, day 334,
  `Week 47`. 334 / 7 is 47 and (334 − 1) / 7 + 1 is 48, so Agenda is
  counting *whole weeks elapsed* rather than numbering them — which means
  the first six days of January come out as `Week 0`. That falls out of the
  only example there is.

One divergence fixed on the way through: the date filter's bracket notation
spelled out three codes and would have shown the other seventeen as the
first. It goes through the one formatter now.


### Category Manager (F9)

A hierarchical tree of all categories. Navigation and the shared list keys are
as described under [Lists and pickers](#lists-and-pickers); these are specific
to this screen:

| Key | Action |
|-----|--------|
| Insert or `o` | Create a sibling below the current category |
| `O` | Create a sibling above the current category |
| `>>` or Ctrl+l or Ctrl+→ | Demote one level |
| `<<` or Ctrl+h or Ctrl+← | Promote one level |
| Ctrl+j / Ctrl+k or Ctrl+↓ / Ctrl+↑ | Move the category down / up among its siblings |
| F2 or `i` | Rename the current category |
| Enter / Shift+Enter | Move down / up, the same as on the View screen |
| Alt+C › Reposition | Move mode: Enter keeps, Esc puts it back |
| Delete or `x` | Delete the current category |
| F6 | Category properties |

Category properties holds the category's name, short name, also-match text,
note and note file, and three Yes/No match settings: **Match cat name** and
**Match short name** decide whether Agenda looks for the category's name, or
its short name, inside item text and assigns what it finds; **Exclusive
children** makes this category's children mutually exclusive, so an item can be
assigned to only one of them at a time. Space steps each, F8 restores the
default, and Enter writes them back.

**Note file takes no text for now.** Agenda has it in both the Item and the
Category Properties box as a typed setting — the name of a separate file to
use as the source of that note, read when the note is displayed and written
when it is edited — so the field is right and an editor for it will come back
with the rest of the typed settings. What was wrong was having the editor on
the category's copy alone, while an item's identical row had none at all. Both
are inert until they can be the same thing. The row still draws whatever value
it holds and the dialog still writes that value back untouched, so a note file
already set in a file survives a trip through the box.

Those three belong to Standard categories alone and are not drawn for any
other kind: matching item text against a name means nothing where the values
are dates or numbers, and a Date category's children are its own date values.
The tab order skips what is not drawn, so Note file wraps round to the name on
such a category rather than walking through fields that are not there.

There is no "create a child" key: make a sibling with `o` and demote it with
`>>`, as you would in VimOutliner. On a root category `o` and `O` both create a
first child, since a root category cannot have a sibling. Level and order are
Ctrl here, as they are on the View screen, where Ctrl+direction moves a column.
Alt on this screen only opens the menus; no verb here takes it.

**Reposition** — Category › Reposition, named as the Item menu's entry is,
since it is the same idea — is those four moves without the Ctrl: `h`/`j`/`k`/`l`
and the plain arrows reorder among siblings and change level, for as long as you
stay in it. Enter keeps the category where the walk left it, Esc puts it back
where it started. It is worth it when a category has a long way to travel. It
used to be reachable by Alt+F10 and to handle only up and down; it is on the
menu now, and does all four.

While it lasts, the category in flight shows a ✥ where its kind indicator
goes, as an item in flight shows an ↕ in place of its bullet, and the status
line names the keys. It has to: the permanent bar there names Ctrl+←/→/↑/↓, which is right everywhere else on the screen but
wrong inside the mode, where the keys are bare and a chord is swallowed.

The mark is not the item's ↕, because a category moves in four directions and
an item in two. Unicode has no four-headed arrow — the move cursor everyone
pictures lives in icon fonts, not in the arrow blocks — so this is the nearest
single cell that radiates from a centre. It is East Asian Width Narrow into the
bargain, which matches the `*` and `#` indicators it stands in for. The item's
↕ is Ambiguous, which is right where it is: the bullet it replaces is Ambiguous
too, so the two agree on a terminal that draws Ambiguous wide.

The whole walk is one edit, exactly as an item's is. Nothing reaches the undo
stack while the category is in flight, Enter commits it as a single step however
far it travelled, and a walk that ends in the shape it started in is no edit at
all. Ctrl+S mid-walk commits it first, so what lands on disk is what the screen
shows.

Esc is not an undo, though: it restores the state the mode captured on the way
in. An item walks home one swap at a time because each step is its own inverse,
but a category move cannot be stepped backwards — promote and demote are not
inverses, and a move can add or drop whole sections across every view. An undo
from inside the walk closes it for the same reason: what the walk would put
back is the very state the undo has just replaced.

### View Manager (F8)

Lists all views. Enter switches to the selected view, F2 or Edit › Edit renames
inline, Delete or `x` deletes with confirmation, F6 or Edit › Properties opens
the view properties dialog, and Edit › Duplicate copies the selected view as
"*name* copy". Insert or `o` adds a view, and Ctrl+j / Ctrl+k (or Ctrl+↓ /
Ctrl+↑) reorder the list.

F4 deleted a view too until it was dropped: Delete and `x` already did, which is
what they do to an item, a section and a category, and F4 is Mark done on the
View screen — the one key that meant two different things on two screens.

In View Properties, Ctrl+j / Ctrl+k (or Ctrl+↓ / Ctrl+↑) reorder the Sections
list while that field is active. Reordering is Ctrl on every screen that has
it, matching the Category Manager.

**View Properties (F6) — Section Select**

Press F3 on the Sections field to open the Section Select picker. Space cycles each category through inclusion states:

| Marker | Meaning |
|--------|---------|
| (space) | Not included |
| `*` | Included as a section (manual) |
| `S` | Subs — all descendant categories are automatically added as sections; updates whenever subcategories are added or removed |
| `A` | All — same as Subs, but also includes the category itself |

`S` and `A` are only available for categories that have subcategories. Categories governed by a parent `S`/`A` rule are shown with `*` and cannot be toggled independently.

### Customize (Alt+T → Customize)

Live color editor. Navigate with arrow keys or hjkl. On any color field, press F2 or type a hex character to begin editing, Space to reset to terminal default. Selecting a built-in theme and then editing a color automatically switches to the Custom scheme with all other colors pre-filled from the chosen theme.

## License

MIT — see [LICENSE](LICENSE).
