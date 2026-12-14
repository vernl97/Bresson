import AppKit
import SwiftUI

/// Start screen shown when no frame or roll is open: a rounded split card
/// with the app identity and primary open actions on the left, and the
/// recently opened rolls on the right.
struct WelcomeView: View {
    @Bindable var store: EditorStore
    @State private var isDropTargeted = false

    private let cardPadding: CGFloat = 0
    private let leftShare: CGFloat = 0.63

    var body: some View {
        GeometryReader { geo in
            let cardWidth = max(0, geo.size.width - cardPadding * 2)
            ZStack {
                WelcomeWindowBackground()
                    .ignoresSafeArea()
                HStack(spacing: 0) {
                    leftPanel
                        .frame(width: cardWidth * leftShare)
                    WelcomeRecentRollsView(store: store)
                        .frame(maxWidth: .infinity, maxHeight: .infinity)
                }
                .frame(maxWidth: .infinity, maxHeight: .infinity)
                .clipShape(RoundedRectangle(cornerRadius: 20, style: .continuous))
                .overlay {
                    RoundedRectangle(cornerRadius: 20, style: .continuous)
                        .strokeBorder(EditorColor.cardHairline, lineWidth: EditorMetrics.hairlineWidth)
                }
                .overlay(alignment: .topLeading) {
                    WelcomeCloseButton { NSApp.keyWindow?.performClose(nil) }
                        .padding(Spacing.l)
                }
                .overlay {
                    if isDropTargeted {
                        RoundedRectangle(cornerRadius: 20, style: .continuous)
                            .strokeBorder(EditorColor.accent, lineWidth: 3)
                            .padding(Spacing.xs)
                            .allowsHitTesting(false)
                    }
                }
                .padding(cardPadding)
            }
            .clipShape(RoundedRectangle(cornerRadius: 20, style: .continuous))
        }
        .dropDestination(for: URL.self) { urls, _ in
            guard !urls.isEmpty else { return false }
            store.openPaths(urls)
            return true
        } isTargeted: { isDropTargeted = $0 }
        .animation(EditorAnimation.controlSpring, value: isDropTargeted)
        .accessibilityIdentifier("welcome-screen")
    }

    // MARK: - Left column

    private var leftPanel: some View {
        ZStack {
            EditorColor.canvas.opacity(EditorColor.welcomePanelOpacity)
            RadialGradient(
                colors: [EditorColor.cardBackground, Color.clear],
                center: UnitPoint(x: 0.5, y: 0.23),
                startRadius: 0,
                endRadius: 340
            )

            VStack(spacing: 0) {
                Spacer().frame(height: 30)
                appIcon
                Spacer().frame(height: Spacing.xs + 1)
                brandLine
                Text("NLP Studio")
                    .appText(.welcomeTitle)
                    .foregroundStyle(EditorColor.foregroundPrimary)
                    .lineLimit(1)
                    .minimumScaleFactor(0.7)
                Spacer().frame(height: Spacing.xxs)
                Text("Version \(version)")
                    .appText(.welcomeVersion)
                    .foregroundStyle(EditorColor.foregroundSecondary)
                Spacer().frame(height: Spacing.xl)
                actions
                Spacer(minLength: Spacing.s)
            }
            .padding(.horizontal, Spacing.xl)
            .padding(.vertical, Spacing.s)
        }
    }

    private var appIcon: some View {
        Group {
            if let image = appIconImage {
                Image(nsImage: image)
                    .resizable()
                    .interpolation(.high)
                    .aspectRatio(contentMode: .fit)
            }
        }
        .frame(width: 120, height: 120)
        .shadow(color: EditorColor.thumbShadow, radius: 16, y: 8)
        .accessibilityHidden(true)
    }

    private var brandLine: some View {
        HStack(spacing: Spacing.xs + 1) {
            Image(systemName: "film")
                .appText(.welcomeFilmSymbol)
            Text("Bresson")
                .appText(.welcomeBrand)
        }
        .foregroundStyle(EditorColor.foregroundPrimary.opacity(0.92))
        .padding(.bottom, Spacing.xxs)
    }

    private var actions: some View {
        VStack(spacing: Spacing.s) {
            Button {
                store.newRollPanel()
            } label: {
                actionLabel("New Roll…", systemImage: "plus.square")
            }
            .buttonStyle(WelcomeActionButtonStyle())
            .accessibilityIdentifier("welcome-new-roll")

            Button {
                store.openPhotosPanel()
            } label: {
                actionLabel("Open Photos…", systemImage: "photo.on.rectangle")
            }
            .buttonStyle(WelcomeActionButtonStyle())
            .accessibilityIdentifier("welcome-open-photos")

            Button {
                store.openFolderPanel()
            } label: {
                actionLabel("Open Film Roll…", systemImage: "folder")
            }
            .buttonStyle(WelcomeActionButtonStyle())
            .accessibilityIdentifier("welcome-open-folder")
        }
        .frame(maxWidth: 328)
        .padding(.horizontal, Spacing.s)
    }

    private func actionLabel(_ title: String, systemImage: String) -> some View {
        HStack(spacing: Spacing.m) {
            Image(systemName: systemImage)
                .appText(.welcomeActionSymbol)
                .frame(width: 20)
            Text(title)
            Spacer(minLength: 0)
        }
    }

    // MARK: - Helpers

    @MainActor private var appIconImage: NSImage? { WelcomeIdentity.appIcon }
    @MainActor private var version: String { WelcomeIdentity.version }
}

/// Lazily resolved once per process instead of re-reading the bundle and
/// re-decoding the PNG on every welcome-screen body evaluation.
@MainActor
private enum WelcomeIdentity {
    static let appIcon: NSImage? = {
        if let url = Bundle.main.url(forResource: "app-icon", withExtension: "png"),
           let image = NSImage(contentsOf: url)
        {
            return image
        }
        return NSApp.applicationIconImage
    }()

    static let version: String = {
        guard let raw = Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String,
              !raw.isEmpty
        else { return "1.0" }
        return raw
    }()
}
