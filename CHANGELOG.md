# KinoChest release notes

## [1.1.4] — 2026-12-26

KinoChest is a desktop application for 64-bit Linux that organises movie and television libraries. It opens videos in your usual media player and keeps a separate AXON Next catalogue for each library. This is the first version for Linux.

### Organise and browse

* Add video folders from your computer, an external drive or a network share. Review the scan before saving the catalogue.
* Browse poster shelves or a compact list, search for titles and switch between seasons on a show’s page. A year in the search tells two shows of one name apart.
* Choose Normal or Large covers and list rows, in a dark or light window.
* Mark movies, episodes and seasons as watched. Use Continue Watching to resume a series or Surprise Me to choose an unwatched title.

### Manage matches and ratings

* Use TMDB, TVDb and OMDb to identify titles. Review proposed matches, correct individual entries and choose a shelf genre.
* **Fix Series Match…** on a show’s page corrects a show that has the wrong information, with its title, years, rating, plot, poster and genre.
* Daily shows are looked up by the day the episode aired, and episodes without a season by their number.
* Check missing episode ratings and inspect the titles that still need attention.
* Rescan after moving or renaming files. KinoChest checks file identities before transferring saved matches and watched status.
* KinoChest notices when videos are moved, renamed or deleted while it is open, also by another computer on a network share. **Rescan** finds new ones.

### Store and maintain your library

* Install KinoChest from a package for Ubuntu, Linux Mint and Debian or for Fedora and openSUSE. **Uninstall KinoChest** removes everything related to it and leaves your movie and television files untouched.
* **Delete…** moves videos to the Trash after a question that says what goes with them. KinoChest deletes nothing outright.
* Export a catalogue for backup and restore matching entries after a rescan. An import that would clear watched marks asks first.
* Share available processors and memory across scans, catalogue checks and browsing. Drive read timings guide the number of simultaneous readers.
* Open the offline [user guide](KCL_Help.html) for instructions and a walkthrough of Find Unmatched.

KinoChest is written in Rust with [Slint](https://slint.dev/) and uses [AXON Next](https://github.com/axonnext/AXONNext) for readable data files. It is released under the [GNU General Public License, version 3 only](LICENSE).
