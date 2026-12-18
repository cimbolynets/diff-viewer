// AppKit spike: the shared diff view (see spikes/README.md) natively, over the Rust core.

import AppKit

// Starts the bench clock and loads the diff before the window opens.
guard let core = dv_open() else { exit(1) }
Core.app = core

let app = NSApplication.shared
app.setActivationPolicy(.regular)
let controller = AppController()
app.delegate = controller
app.run()
