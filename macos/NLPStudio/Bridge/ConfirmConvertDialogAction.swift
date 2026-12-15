import Foundation

struct ConfirmConvertDialogAction: Encodable {
    var kind = "confirm_convert_dialog"
    var dialog: WireConvertDialog
}
