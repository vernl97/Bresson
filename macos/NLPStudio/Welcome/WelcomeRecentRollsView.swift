import AppKit
import SwiftUI

/// Right column of the welcome screen: recently opened film rolls from the
/// session's persisted projects list, or the quiet empty message.
struct WelcomeRecentRollsView: View {
    @Bindable var store: EditorStore

    var body: some View {
        ZStack {
            EditorColor.panelBackground.opacity(EditorColor.welcomePanelOpacity)

            if let projects = store.roll?.projects, !projects.isEmpty {
                ScrollView(.vertical) {
                    LazyVStack(alignment: .leading, spacing: Spacing.xs) {
                        Text("Recent Rolls")
                            .appText(.welcomeSection)
                            .foregroundStyle(EditorColor.foregroundTertiary)
                            .padding(.horizontal, Spacing.s)
                            .padding(.bottom, Spacing.xs)

                        ForEach(projects, id: \.dir) { project in
                            WelcomeRecentRollRow(store: store, project: project)
                                .accessibilityIdentifier(
                                    "welcome-recent-roll-\(projects.firstIndex { $0.dir == project.dir } ?? 0)"
                                )
                        }
                    }
                    .padding(Spacing.l + Spacing.xs)
                    .frame(maxWidth: .infinity, alignment: .leading)
                }
                .scrollIndicators(.hidden)
            } else {
                Text("No recently used rolls")
                    .appText(.welcomeMessage)
                    .foregroundStyle(EditorColor.foregroundPrimary.opacity(0.92))
                    .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .leading)
                    .padding(.horizontal, Spacing.l + Spacing.xs)
            }
        }
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("welcome-recent-rolls")
    }
}

private struct WelcomeRecentRollRow: View {
    @Bindable var store: EditorStore
    let project: WireProjectRow
    @State private var isHovering = false

    var body: some View {
        Button {
            store.openPaths([URL(fileURLWithPath: project.dir, isDirectory: true)])
        } label: {
            HStack(spacing: Spacing.s + 2) {
                WelcomeRecentRollCover(store: store, coverId: project.cover_ids.first)
                VStack(alignment: .leading, spacing: Spacing.xxs) {
                    Text(title)
                        .appText(.welcomeRowTitle)
                        .foregroundStyle(EditorColor.foregroundPrimary)
                        .lineLimit(1)
                    Text(subtitle)
                        .appText(.welcomeRowMeta)
                        .foregroundStyle(EditorColor.foregroundSecondary)
                        .lineLimit(1)
                }
                Spacer(minLength: 0)
            }
            .padding(Spacing.s - Spacing.xxs)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background {
                RoundedRectangle(cornerRadius: Radius.m, style: .continuous)
                    .fill(isHovering ? EditorColor.cardBackground : Color.clear)
            }
            .contentShape(RoundedRectangle(cornerRadius: Radius.m, style: .continuous))
        }
        .buttonStyle(.plain)
        .onHover { isHovering = $0 }
        .animation(EditorAnimation.controlSpring, value: isHovering)
        .help(project.dir)
        .contextMenu {
            Button("Show in Finder") { revealInFinder() }
            Divider()
            Button("Remove from Recent") { store.removeProject(project.dir) }
        }
    }

    private var title: String {
        if let name = project.summary?.info?.name.trimmingCharacters(in: .whitespacesAndNewlines),
           !name.isEmpty
        {
            return name
        }
        let folder = URL(fileURLWithPath: project.dir).lastPathComponent
        return folder.isEmpty ? project.dir : folder
    }

    private var subtitle: String {
        guard let summary = project.summary else { return "Loading…" }
        guard summary.exists else { return "Folder not found" }
        guard summary.loaded else { return "Loading…" }
        var parts: [String] = []
        if let stock = summary.info?.metadata.film_stock.trimmingCharacters(in: .whitespacesAndNewlines),
           !stock.isEmpty
        {
            parts.append(stock)
        }
        parts.append(summary.count == 1 ? "1 frame" : "\(summary.count) frames")
        if let edited = summary.edited {
            parts.append(Self.timeAgo(since: edited))
        }
        return parts.joined(separator: " · ")
    }

    private func revealInFinder() {
        NSWorkspace.shared.activateFileViewerSelecting([URL(fileURLWithPath: project.dir)])
    }

    /// Mirrors `time_ago` in `src/session/roll.rs`.
    private static func timeAgo(since unixSeconds: UInt64) -> String {
        let now = UInt64(max(0, Date().timeIntervalSince1970))
        let secs = now >= unixSeconds ? now - unixSeconds : 0
        let day: UInt64 = 86_400
        func plural(_ n: UInt64, _ unit: String) -> String {
            "\(n) \(unit)\(n == 1 ? "" : "s") ago"
        }
        switch secs / day {
        case 0: return "Today"
        case 1: return "Yesterday"
        case 2...13: return plural(secs / day, "day")
        case 14...59: return plural(secs / day / 7, "week")
        case 60...729: return plural(secs / day / 30, "month")
        default: return plural(secs / day / 365, "year")
        }
    }
}

/// Leaf view owning the cover thumbnail dictionary lookup so cover churn does
/// not re-evaluate the row's text and hover styling.
private struct WelcomeRecentRollCover: View {
    let store: EditorStore
    let coverId: UInt64?

    var body: some View {
        Group {
            if let coverId, let image = store.thumbImages[coverId] {
                Image(nsImage: image)
                    .resizable()
                    .scaledToFill()
            } else {
                Image(systemName: "film.stack")
                    .appText(.welcomeActionSymbol)
                    .foregroundStyle(EditorColor.foregroundSecondary)
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
                    .background(EditorColor.cardBackground)
            }
        }
        .frame(width: 52, height: 40)
        .clipShape(RoundedRectangle(cornerRadius: Radius.s, style: .continuous))
        .overlay {
            RoundedRectangle(cornerRadius: Radius.s, style: .continuous)
                .strokeBorder(EditorColor.cardHairline, lineWidth: EditorMetrics.hairlineWidth)
        }
        .task(id: coverId) {
            if let id = coverId { store.requestThumbnail(id) }
        }
    }
}
