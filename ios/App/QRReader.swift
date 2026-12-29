import SwiftUI
import VisionKit
import Vision

struct QRReader: UIViewControllerRepresentable {
    let receive: (String) -> Void
    func makeCoordinator() -> Delegate { Delegate(receive) }
    func makeUIViewController(context: Context) -> DataScannerViewController {
        let reader = DataScannerViewController(recognizedDataTypes: [.barcode(symbologies: [.qr])],
            recognizesMultipleItems: false, isHighlightingEnabled: true)
        reader.delegate = context.coordinator
        DispatchQueue.main.async {
            do { try reader.startScanning() }
            catch { context.coordinator.finish("") }
        }
        return reader
    }
    func updateUIViewController(_ reader: DataScannerViewController, context: Context) {}
    static func dismantleUIViewController(_ reader: DataScannerViewController, coordinator: Delegate) {
        reader.stopScanning()
    }
    @MainActor final class Delegate: NSObject, DataScannerViewControllerDelegate {
        var callback: ((String) -> Void)?
        init(_ callback: @escaping (String) -> Void) { self.callback = callback }
        func finish(_ text: String) { callback?(text); callback = nil }
        func dataScanner(_ scanner: DataScannerViewController, didAdd addedItems: [RecognizedItem],
                         allItems: [RecognizedItem]) {
            for case .barcode(let barcode) in addedItems {
                if let text = barcode.payloadStringValue {
                    scanner.stopScanning()
                    finish(text)
                    return
                }
            }
        }
    }
}
