import Foundation

/// Welcome-screen recent rolls and the `isWelcome` screen predicate.
@MainActor
extension EditorStore {
    /// No frame and no roll open: the welcome start screen is showing.
    var isWelcome: Bool { !hasOpenFrame && !hasOpenRoll }

    /// Ask the session for each recent project's details and cover images
    /// once. `request_roll_cover` inserts a summary row immediately, so a
    /// project with a `summary` has already been requested.
    func requestProjectCoversIfNeeded() {
        guard isWelcome, let projects = roll?.projects else { return }
        var requested = false
        for project in projects where project.summary == nil && !project.dir.isEmpty {
            if bridge.dispatch(["kind": "request_roll_cover", "dir": project.dir]) {
                requested = true
            }
        }
        if requested {
            refreshSnapshots()
            refreshPreviewIfNeeded(force: false)
        }
    }

    func removeProject(_ dir: String) {
        send("remove_project", ["dir": dir])
    }
}
