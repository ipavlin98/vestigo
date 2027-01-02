# Changelog

What changed in each release of Vestigo. The newest version is on top.

## [0.5.0] — 2027-01-02

- The Vestigo window lists every match, not just the first 400: more rows load unnoticed as you scroll, and sorting by any column covers all matches.
- Folder sizes: click *Calculate* in the size column or turn on *Folder sizes* in Settings, Index. They come from the index and stay up to date.
- Switches slide smoothly, and the ring behind the chosen color circle glides to the new choice.
- The arrows of drop-down lists and folding rows turn smoothly as they open and close.
- A submenu reads as one surface with the menu it opens from: one outline, with smooth inner corners, and one shadow.
- Submenus open at once, without a pause, even for folders with hundreds of files.
- Color circles have no outlines, and the icon for picking your own color is larger and easier to see.
- Icons are sharper: the soft edges of their lines are no longer brightened.
- The reset button in Settings keeps the same distance from the control beside it everywhere, and showing it no longer wraps the text of the row again.

## [0.4.0] — 2026-12-29

- *Blur behind windows* has levels: light, medium and strong, and each window's own radius under *Fine-tuning*. Opaque windows turn slightly transparent with it and opaque again when it is switched off; transparency you chose yourself stays.
- Background blur follows rounded corners on Windows 10 instead of showing as a rectangle around the window, and fades in together with its window.
- The search bar grows into the Vestigo window with blur on too.
- Folder navigation (`Alt+L`, `Alt+.`, folder marks, and typed or pasted paths) now lists contents and searches inside folders whose path contains spaces instead of splitting the path at the first space.
- Shortcuts and double `Ctrl` work again over a maximized window when the taskbar hides itself or is on another monitor. Full-screen games, videos and presentations still keep all their keys.
- Menus: moving the pointer diagonally into an open submenu no longer switches to the items it passes over.
- Menus: no more gaps between the items of a group, so the selection and the cursor no longer flicker as the pointer moves along them.
- Menus and dropdown lists: the corners of the highlighted item follow the rounded corners around them.
- Every setting that differs from its default shows a reset button next to it that restores the default. In a theme it returns the value to the theme's own, and the one next to *Theme* drops all changes to the chosen theme. Built-in filters, actions and commands have it too.
- Resize the results columns by dragging the dividers between their headers. Vestigo remembers the widths with and without the preview pane; a double click on a divider brings the original widths back. A narrow date column shortens the date step by step: first the time goes, then the day, then the month. A column never gets narrower than its name: once it is that narrow, the next ones give way. The dividers show while the pointer is over the header.
- Add a Simplified Chinese interface, selected automatically on Simplified Chinese Windows installations.
- Rounded window corners are smooth: the window shape no longer cuts single pixels off their edge.
- Tooltips and dropdown lists always line up with what they belong to; at 125 % and 150 % they could be a pixel off, depending on where the pointer was.

## [0.3.0] — 2026-12-08

- The search window opens at once even after Vestigo sat unused for a long time: its first frame no longer waits for Windows to bring paged-out memory back.

## [0.2.0] — 2026-11-24

- The search window and the bar in Explorer and file dialogs open faster both when idle and on a busy computer: Vestigo locks its working set against Windows trimming (up to a safe share of RAM), opts the whole process out of background throttling and raises its CPU and GPU priority ahead of background work, skips redundant repaints and duplicate shell/shortcut lookups on open, and catches new file dialogs sooner.
- The search window opens from the hotkey or double Ctrl right after it was closed by a click outside it; before, it ignored them for half a second.
- Search lifts what you use in Windows, below what you open from Vestigo: files recently opened in any program, the folders you opened them from, and the programs you work in, wherever they were started. Folders you only pass through while browsing get nothing. Turn it off in *Settings → Index → System*.

## [0.1.2] — 2026-11-17

- A maximized Open or Save dialog, or one with no room above or below it, now gets the search bar right under its bottom edge and the results over the dialog, instead of a bar pushed into the dialog with no results.
- The search bar under dialogs and in Explorer is a little lower, as tall as its result rows.

## [0.1.1] — 2026-11-14

- The search window and the bar in Explorer open as fast after Vestigo has been idle for a while as they do right after the last use: Windows no longer pages out its memory while it waits.

## [0.1.0] — 2026-11-10

The first public release.

- Instant search for files, folders and apps from the NTFS file table, kept current by the change journal.
- Typo-tolerant matching, initials, and queries typed in the wrong keyboard layout.
- Filters in the query: kinds, extensions, dates, sizes, paths.
- Folder navigation from the keyboard, with folder marks.
- Search inside documents with `full:` (off by default).
- Preview card, actions with the Windows context menu, custom commands and web searches.
- The search bar inside Explorer windows, on the desktop and under Open and Save dialogs.
- The Vestigo window: kinds with counts, date filter, sortable columns, preview pane.
- Five built-in themes and a theme editor.
- English and Russian interface.
- Updates from GitHub: checked at startup and once a day, installed with one click, for the installed and the portable
  copy alike.
- Builds for x64, x86 and ARM64.
