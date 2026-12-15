import SwiftUI

struct AppTextStyle: Sendable {
    enum FontSource: Sendable {
        /// A semantic system text style that scales natively with Dynamic Type.
        case semantic(Font)
        /// A fixed base point size that scales relative to a semantic style.
        case scaled(baseSize: CGFloat, weight: Font.Weight, relativeTo: Font.TextStyle)
    }

    let source: FontSource
    let tracking: CGFloat
    let textCase: Text.Case?

    init(font: Font, tracking: CGFloat = 0, textCase: Text.Case? = nil) {
        self.source = .semantic(font)
        self.tracking = tracking
        self.textCase = textCase
    }

    private init(
        scaledSize: CGFloat,
        weight: Font.Weight = .regular,
        relativeTo textStyle: Font.TextStyle,
        tracking: CGFloat = 0,
        textCase: Text.Case? = nil
    ) {
        self.source = .scaled(baseSize: scaledSize, weight: weight, relativeTo: textStyle)
        self.tracking = tracking
        self.textCase = textCase
    }

    private init(source: FontSource, tracking: CGFloat, textCase: Text.Case?) {
        self.source = source
        self.tracking = tracking
        self.textCase = textCase
    }

    /// The unscaled system font at the style's base point size.
    var font: Font {
        switch source {
        case let .semantic(font):
            return font
        case let .scaled(baseSize, weight, _):
            return .system(size: baseSize, weight: weight)
        }
    }

    /// Same style without any case transform — for filenames, film stocks, user text.
    var original: AppTextStyle {
        AppTextStyle(source: source, tracking: tracking, textCase: nil)
    }

    // System text styles first so San Francisco optical sizing and tracking work natively.
    static let original = AppTextStyle(font: .body)
    static let panelTitle = AppTextStyle(font: .headline.weight(.semibold))
    static let cardTitle = AppTextStyle(font: .callout.weight(.semibold))
    static let body = AppTextStyle(font: .body)
    static let controlLabel = AppTextStyle(font: .callout.weight(.medium))
    static let tabularValue = AppTextStyle(font: .callout.monospacedDigit())
    static let caption = AppTextStyle(font: .caption)
    static let micro = AppTextStyle(font: .caption2.weight(.semibold))
    static let hudBadge = AppTextStyle(font: .caption2.weight(.semibold).monospacedDigit())
    static let toolbarSymbol = AppTextStyle(font: .title3.weight(.medium))
    static let panelSymbol = AppTextStyle(font: .body.weight(.medium))
    static let cardSymbol = AppTextStyle(font: .callout.weight(.medium))
    static let zoomStepSymbol = AppTextStyle(scaledSize: 8, weight: .semibold, relativeTo: .caption2)

    // Welcome screen type
    static let welcomeTitle = AppTextStyle(scaledSize: 42, weight: .bold, relativeTo: .largeTitle)
    static let welcomeBrand = AppTextStyle(scaledSize: 16, weight: .semibold, relativeTo: .callout)
    static let welcomeVersion = AppTextStyle(scaledSize: 13, weight: .medium, relativeTo: .footnote)
    static let welcomeAction = AppTextStyle(scaledSize: 14, weight: .semibold, relativeTo: .callout)
    static let welcomeActionSymbol = AppTextStyle(scaledSize: 16, weight: .medium, relativeTo: .callout)
    static let welcomeFilmSymbol = AppTextStyle(scaledSize: 12, weight: .semibold, relativeTo: .caption)
    static let welcomeSection = AppTextStyle(scaledSize: 11, weight: .semibold, relativeTo: .caption2)
    static let welcomeRowTitle = AppTextStyle(scaledSize: 13, weight: .semibold, relativeTo: .footnote)
    static let welcomeRowMeta = AppTextStyle(scaledSize: 11.5, relativeTo: .caption2)
    static let welcomeMessage = AppTextStyle(scaledSize: 16, weight: .semibold, relativeTo: .callout)
    static let welcomeCloseSymbol = AppTextStyle(scaledSize: 8, weight: .bold, relativeTo: .caption2)
}

private struct AppTextModifier: ViewModifier {
    let style: AppTextStyle
    @ScaledMetric private var scaledSize: CGFloat

    init(style: AppTextStyle) {
        self.style = style
        switch style.source {
        case .semantic:
            _scaledSize = ScaledMetric(wrappedValue: 0, relativeTo: .body)
        case let .scaled(baseSize, _, relativeTo):
            _scaledSize = ScaledMetric(wrappedValue: baseSize, relativeTo: relativeTo)
        }
    }

    private var resolvedFont: Font {
        switch style.source {
        case let .semantic(font):
            return font
        case let .scaled(_, weight, _):
            return .system(size: scaledSize, weight: weight)
        }
    }

    @ViewBuilder
    func body(content: Content) -> some View {
        if style.tracking == 0, style.textCase == nil {
            content.font(resolvedFont)
        } else if let textCase = style.textCase {
            content
                .font(resolvedFont)
                .tracking(style.tracking)
                .textCase(textCase)
        } else {
            content
                .font(resolvedFont)
                .tracking(style.tracking)
        }
    }
}

extension View {
    func appText(_ style: AppTextStyle) -> some View {
        modifier(AppTextModifier(style: style))
    }

    func appTextOriginal() -> some View {
        appText(.original)
    }
}
