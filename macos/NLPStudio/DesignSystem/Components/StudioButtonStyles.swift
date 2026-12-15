import SwiftUI

// MARK: - Pill button (Pixelmator "Automatisch verbessern" / "Zurücksetzen" capsule)

struct PixelmatorPillButtonStyle: ButtonStyle {
    var isCompact: Bool = false

    func makeBody(configuration: Configuration) -> some View {
        PillButtonLabel(configuration: configuration, isProminent: false, isCompact: isCompact)
    }
}

struct PixelmatorPrimaryButtonStyle: ButtonStyle {
    var isCompact: Bool = false

    func makeBody(configuration: Configuration) -> some View {
        PillButtonLabel(configuration: configuration, isProminent: true, isCompact: isCompact)
    }
}

private struct PillButtonLabel: View {
    let configuration: ButtonStyleConfiguration
    let isProminent: Bool
    let isCompact: Bool

    @Environment(\.isEnabled) private var isEnabled
    @State private var isHovering = false

    private var fill: Color {
        if isProminent {
            if configuration.isPressed { return EditorColor.accentPressed }
            return isHovering ? EditorColor.accentHover : EditorColor.accent
        }
        if configuration.isPressed { return EditorColor.controlSurfacePressed }
        return isHovering ? EditorColor.controlSurfaceHover : EditorColor.controlSurface
    }

    var body: some View {
        configuration.label
            .appText(.controlLabel)
            .foregroundStyle(isProminent ? EditorColor.onAccent : EditorColor.foregroundPrimary)
            .padding(.horizontal, isCompact ? Spacing.m : Spacing.l)
            .frame(minHeight: isCompact ? EditorMetrics.compactPillButtonHeight : EditorMetrics.pillButtonHeight)
            .background {
                Capsule(style: .continuous).fill(fill)
            }
            .overlay {
                Capsule(style: .continuous)
                    .strokeBorder(EditorColor.controlHairline, lineWidth: EditorMetrics.hairlineWidth)
            }
            .opacity(isEnabled ? 1 : EditorMetrics.disabledOpacity)
            .contentShape(Capsule(style: .continuous))
            .onHover { isHovering = $0 }
            .animation(EditorAnimation.controlSpring, value: isHovering)
    }
}

// MARK: - Tool button (Pixelmator white circle + dark glyph when active)

struct PixelmatorToolButtonStyle: ButtonStyle {
    var isActive: Bool = false
    var diameter: CGFloat = EditorMetrics.toolButtonDiameter

    func makeBody(configuration: Configuration) -> some View {
        ToolButtonLabel(configuration: configuration, isActive: isActive, diameter: diameter)
    }
}

private struct ToolButtonLabel: View {
    let configuration: ButtonStyleConfiguration
    let isActive: Bool
    let diameter: CGFloat

    @Environment(\.isEnabled) private var isEnabled
    @State private var isHovering = false

    private var fill: Color {
        if isActive { return EditorColor.activeToolBackground }
        return isHovering ? EditorColor.toolHoverBackground : Color.clear
    }

    var body: some View {
        configuration.label
            // Match native toolbar item symbols so the tool pill and the
            // adjacent action pills share the same icon scale and baseline.
            .font(.system(size: EditorMetrics.toolbarIconSize, weight: .medium))
            .foregroundStyle(isActive ? EditorColor.activeToolForeground : EditorColor.foregroundPrimary)
            .frame(width: diameter, height: diameter)
            .background { Circle().fill(fill) }
            .shadow(color: isActive ? EditorColor.thumbShadow : .clear, radius: EditorMetrics.thumbShadowRadius, y: EditorMetrics.thumbShadowYOffset)
            .opacity(isEnabled ? 1 : EditorMetrics.disabledOpacity)
            .contentShape(Circle())
            .onHover { isHovering = $0 }
    }
}

// MARK: - Quiet icon button

struct PixelmatorIconButtonStyle: ButtonStyle {
    var diameter: CGFloat = EditorMetrics.iconButtonDiameter

    func makeBody(configuration: Configuration) -> some View {
        IconButtonLabel(configuration: configuration, diameter: diameter)
    }
}

private struct IconButtonLabel: View {
    let configuration: ButtonStyleConfiguration
    let diameter: CGFloat

    @Environment(\.isEnabled) private var isEnabled
    @State private var isHovering = false

    private var fill: Color {
        if configuration.isPressed { return EditorColor.controlSurfacePressed }
        return isHovering ? EditorColor.controlSurfaceHover : Color.clear
    }

    var body: some View {
        configuration.label
            .foregroundStyle(isEnabled ? EditorColor.foregroundPrimary : EditorColor.disabledForeground)
            .frame(width: diameter, height: diameter)
            .background { Circle().fill(fill) }
            .opacity(isEnabled ? 1 : EditorMetrics.disabledOpacity)
            .contentShape(Circle())
            .onHover { isHovering = $0 }
            .animation(EditorAnimation.controlSpring, value: isHovering)
    }
}

// MARK: - Crop wide / row button

/// Full-width rounded-rectangle button (Auto Crop, Auto Straighten, the
/// footer actions) — the reference's shape, not a capsule.
struct CropWideButtonStyle: ButtonStyle {
    var isProminent: Bool = false

    func makeBody(configuration: Configuration) -> some View {
        CropWideButton(configuration: configuration, isProminent: isProminent)
    }
}

private struct CropWideButton: View {
    let configuration: ButtonStyleConfiguration
    let isProminent: Bool

    @Environment(\.isEnabled) private var isEnabled
    @State private var isHovering = false

    private var fill: Color {
        if isProminent {
            if configuration.isPressed { return EditorColor.accentPressed }
            return isHovering ? EditorColor.accentHover : EditorColor.accent
        }
        if configuration.isPressed { return EditorColor.controlSurfacePressed }
        return isHovering ? EditorColor.controlSurfaceHover : EditorColor.controlSurface
    }

    var body: some View {
        configuration.label
            .appText(.controlLabel)
            .foregroundStyle(isProminent ? EditorColor.onAccent : EditorColor.foregroundPrimary)
            .frame(maxWidth: .infinity)
            .frame(height: EditorMetrics.pillButtonHeight)
            .background {
                RoundedRectangle(cornerRadius: Radius.control, style: .continuous).fill(fill)
            }
            .opacity(isEnabled ? 1 : EditorMetrics.disabledOpacity)
            .contentShape(RoundedRectangle(cornerRadius: Radius.control, style: .continuous))
            .onHover { isHovering = $0 }
            .animation(EditorAnimation.controlSpring, value: isHovering)
    }
}

/// Equal-width rounded button for the crop transform strip.
struct CropRowButtonStyle: ButtonStyle {
    var isActive: Bool = false

    func makeBody(configuration: Configuration) -> some View {
        CropRowButton(configuration: configuration, isActive: isActive)
    }
}

private struct CropRowButton: View {
    let configuration: ButtonStyleConfiguration
    let isActive: Bool
    @State private var isHovering = false

    var body: some View {
        configuration.label
            .font(.system(size: EditorMetrics.toolbarIconSize, weight: .medium))
            .foregroundStyle(isActive ? EditorColor.activeToolForeground : EditorColor.foregroundPrimary)
            .frame(maxWidth: .infinity)
            .frame(height: EditorMetrics.pillButtonHeight)
            .background {
                RoundedRectangle(cornerRadius: Radius.control, style: .continuous)
                    .fill(isActive ? EditorColor.activeToolBackground
                          : (isHovering ? EditorColor.controlSurfaceHover : EditorColor.controlSurface))
            }
            .contentShape(RoundedRectangle(cornerRadius: Radius.control, style: .continuous))
            .onHover { isHovering = $0 }
            .animation(EditorAnimation.controlSpring, value: isHovering)
    }
}
