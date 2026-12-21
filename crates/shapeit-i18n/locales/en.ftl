# The window
app-title = ShapeIt
start-heading = Start
start-empty = No documents yet. Recent files will appear here.
start-new-document = New document
start-new-document-unavailable = Documents arrive with the kernel in the next phase of the work.
settings-theme = Theme
theme-system = System
settings-language = Language

# The command line
cli-about = ShapeIt — CAD for sketches, solids, assemblies and drawings.
cli-mcp = Local MCP server for AI agents.
cli-serve = The window in a browser, for tests and remote viewing.
cli-run = Run a batch of commands.
cli-export = Export a document.
cli-not-yet = The "{ $command }" command is not available in this version yet.
cli-not-yet-next = Run "shapeit" without arguments to open the window.
error-window = The window could not be opened: { $reason }
error-window-next = Update the video driver. If that does not help, report the problem with the text above.

# Commands
cmd-settings = Settings…
cmd-quit = Quit
menu-file = File

# Settings
settings-title = Settings
settings-accent = Accent colour
settings-accent-fixed = High contrast themes use their own accent.
language-system = As in the system
settings-saved-elsewhere = Settings are kept in { $path }
settings-set-aside = The settings file could not be read, so the defaults are used. The old file is kept as { $path }.
settings-save-failed = The settings could not be saved: { $reason }
settings-save-failed-next = Check that the folder { $path } exists and can be written to.
notice-dismiss = OK

# Numbers
number-empty = Enter a number.
number-several-separators = A number has one decimal separator: 2,5 or 2.5.
number-invalid = This is not a number. Examples: 12,5 · -3 · 1 500 · 2e3
number-out-of-range = The number is too large.

# Secrets
secret-unavailable = The system keyring is not available, so the key was not saved.
secret-unavailable-next = On Linux, install and start a Secret Service such as GNOME Keyring or KeePassXC, then try again.

# Help menu and updates
menu-help = Help
cmd-check-updates = Check for updates
cmd-about = About ShapeIt
about-title = About ShapeIt
about-version = Version { $version }
about-license = Licensed under the Apache License 2.0.
about-privacy = No account, no telemetry. The network is used only as listed in PRIVACY.md.
about-link-privacy = Privacy
about-link-license = License
about-link-notice = Third-party notices
update-checking = Checking for updates…
update-none = You have the latest version.
update-available = ShapeIt { $version } is available.
update-portable = Download it from the releases page; this copy does not update itself.
update-now = Update
update-later = Later
update-skip = Skip this version
update-open-page = Open the releases page
update-downloading = Downloading and checking the update…
update-ready = The update is installed. ShapeIt will start again.
settings-check-updates = Check for updates on start
update-error-network = Could not reach the update server: { $reason }
update-error-network-next = Check the internet connection and try again from Help → Check for updates.
update-error-manifest = The description of the latest release could not be read.
update-error-manifest-next = Try again later; if it repeats, report the problem.
update-error-signature = The downloaded update is not signed by ShapeIt, so it was not installed.
update-error-signature-next = Nothing was changed. Download the new version from the releases page.
update-error-install = The update could not be installed: { $reason }
update-error-install-next = Download the new version from the releases page and install it by hand.

# Assets
assets-damaged = Part of the built-in content of ShapeIt is missing or damaged.
assets-damaged-next = Reinstall ShapeIt or unpack the portable archive again; your documents are not affected.

# Accent and theme editor
accent-system = System
theme-edit = Edit theme…
theme-import = Import theme…
theme-imported = Theme “{ $name }” imported.
theme-import-failed = The theme file could not be read: { $reason }
theme-import-failed-next = Choose a .toml file exported from ShapeIt.
theme-save-failed = The theme could not be saved: { $reason }
theme-file-filter = ShapeIt theme
theme-exported = Saved to { $path }
theme-export-failed = Could not save the theme: { $reason }
theme-editor-title = Theme editor
theme-editor-new-name = My theme
theme-editor-name = Name
theme-editor-dark = Dark theme
theme-editor-save = Save
theme-editor-cancel = Cancel
theme-editor-export = Export…
theme-editor-delete = Delete theme
theme-editor-contrast-ok = All text and marks are readable on every surface.
theme-editor-contrast-low = Some colours are hard to read:
theme-editor-contrast-pair = { $fg } on { $bg }: { $ratio }:1, needs { $min }:1
theme-editor-contrast-more = …and { $count } more
theme-editor-invalid = A colour of this theme is invalid.
theme-color-surface = Background
theme-color-surface-sunken = Sunken background
theme-color-surface-raised = Raised background
theme-color-border = Borders
theme-color-text = Text
theme-color-text-muted = Secondary text
theme-color-danger = Errors
theme-color-warning = Warnings
theme-color-success = Success
theme-color-diff-added = Added
theme-color-diff-removed = Removed
theme-color-diff-changed = Changed
theme-color-accent = Accent
theme-color-on-accent = Text on accent

# Rendering
render-fell-back = The graphics card could not be used, so ShapeIt draws in software. It works, but more slowly; updating the graphics driver usually helps.
settings-graphics = Graphics
settings-software-render = Software rendering
settings-software-render-hint = Draw without the graphics card. Slower; for machines whose graphics driver fails. Takes effect after a restart.
cli-software-render = Draw without the graphics card, with the software rasteriser of the system

# Help, reports and moving settings
cmd-help = Help
cmd-report-problem = Report a problem…
cmd-export-settings = Export settings…
cmd-import-settings = Import settings…
help-title = Help
help-search = Search
help-nothing-found = Nothing found. Try other words.
report-title = Report a problem
report-intro = Nothing is sent from here. Add what you did and what you expected, then copy the text or save it, and attach it to an issue. Folder and user names, keys and e-mail addresses have been removed.
report-text = Report
report-copy = Copy
report-copied = Copied to the clipboard.
report-save = Save…
report-saved = Saved to { $path }
report-save-failed = Could not save the report: { $reason }
report-open-issues = Open the issue page
report-file-filter = Text
crash-last-time = ShapeIt closed unexpectedly last time. Help → Report a problem includes what happened, if you want to report it.
settings-file-filter = ShapeIt settings
settings-exported = Settings saved to { $path }. Keys are not included: they stay in the system keyring.
settings-export-failed = Could not save the settings: { $reason }
settings-imported = Settings and themes imported.
settings-import-failed = The settings file could not be read: { $reason }
settings-import-failed-next = Choose a file exported from ShapeIt with Export settings.
theme-editor-viewport = 3D view
theme-color-background-top = Background, top
theme-color-background-bottom = Background, bottom
theme-color-grid-minor = Grid, fine lines
theme-color-grid-major = Grid, main lines
theme-color-axis-x = X axis
theme-color-axis-y = Y axis
theme-color-axis-z = Z axis
theme-color-edges = Edges
theme-color-faces = Faces
menu-view = View
cmd-view-frame = Show all
cmd-view-front = Front
cmd-view-back = Back
cmd-view-right = Right
cmd-view-left = Left
cmd-view-top = Top
cmd-view-bottom = Bottom
cmd-view-isometric = Isometric
cmd-view-projection = Perspective or orthographic
viewport-label = 3D view
viewcube-label = Orientation cube
start-close = Close
render-software-note = Software rendering is on: this happens in virtual machines and over remote desktop. Everything works, but large models turn more slowly.
render-software-help = Learn more
render-software-hide = Hide
cli-mcp-failed = The MCP connection broke off: { $reason }
