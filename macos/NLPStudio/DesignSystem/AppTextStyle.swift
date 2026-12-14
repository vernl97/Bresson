import SwiftUI

struct AppTextStyle: Sendable {
    let font: Font
    let tracking: CGFloat
    let textCase: Text.Case?

    init(font: Font, tracking: CGFloat = 0, textCase: Text.Case? = nil) {
        self.font = font
        self.tracking = tracking
        self.textCase = textCase
    }

    /// Same style without any case transform — for filenames, film stocks, user text.
    var original: AppTextStyle {
        AppTextStyle(font: font, tracking: tracking, textCase: nil)
    }

    // System text styles first so San Francisco optical sizing and tracking work natively.
    static let original = AppTextStyle(font: .body)
    static let panelTitle = AppTextStyle(font: .headline.weight(.semibold))
    static let cardTitle = AppTextStyle(font: .subheadline.weight(.semibold))
    static let body = AppTextStyle(font: .body)
    static let controlLabel = AppTextStyle(font: .callout.weight(.medium))
    static let tabularValue = AppTextStyle(font: .callout.monospacedDigit())
    static let caption = AppTextStyle(font: .caption)
    static let micro = AppTextStyle(font: .caption2.weight(.semibold))
    static let hudBadge = AppTextStyle(font: .caption2.weight(.semibold).monospacedDigit())
    static let toolbarSymbol = AppTextStyle(font: .title3.weight(.medium))
    static let panelSymbol = AppTextStyle(font: .body.weight(.medium))
    static let cardSymbol = AppTextStyle(font: .callout.weight(.medium))
    static let zoomStepSymbol = AppTextStyle(font: .system(size: 8, weight: .semibold))

    // Welcome screen type
    static let welcomeTitle = AppTextStyle(font: .system(size: 42, weight: .bold))
    static let welcomeBrand = AppTextStyle(font: .system(size: 16, weight: .semibold))
    static let welcomeVersion = AppTextStyle(font: .system(size: 13, weight: .medium))
    static let welcomeAction = AppTextStyle(font: .system(size: 14, weight: .semibold))
    static let welcomeActionSymbol = AppTextStyle(font: .system(size: 16, weight: .medium))
    static let welcomeFilmSymbol = AppTextStyle(font: .system(size: 12, weight: .semibold))
    static let welcomeSection = AppTextStyle(font: .system(size: 11, weight: .semibold))
    static let welcomeRowTitle = AppTextStyle(font: .system(size: 13, weight: .semibold))
    static let welcomeRowMeta = AppTextStyle(font: .system(size: 11.5))
    static let welcomeMessage = AppTextStyle(font: .system(size: 16, weight: .semibold))
    static let welcomeCloseSymbol = AppTextStyle(font: .system(size: 8, weight: .bold))
}

private struct AppTextModifier: ViewModifier {
    let style: AppTextStyle

    @ViewBuilder
    func body(content: Content) -> some View {
        if style.tracking == 0, style.textCase == nil {
            content.font(style.font)
        } else if let textCase = style.textCase {
            content
                .font(style.font)
                .tracking(style.tracking)
                .textCase(textCase)
        } else {
            content
                .font(style.font)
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
