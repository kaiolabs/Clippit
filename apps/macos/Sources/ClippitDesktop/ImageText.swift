import Foundation
import ImageIO
import Vision

public enum ImageText {
    public static func recognize(_ data: Data) throws -> String {
        guard data.count <= 20 * 1024 * 1024,
              let source = CGImageSourceCreateWithData(data as CFData, nil),
              let properties = CGImageSourceCopyPropertiesAtIndex(source, 0, nil) as? [CFString: Any],
              let width = properties[kCGImagePropertyPixelWidth] as? Int,
              let height = properties[kCGImagePropertyPixelHeight] as? Int,
              width > 0, height > 0, width <= 8192, height <= 8192,
              width <= 16_777_216 / height,
              let image = CGImageSourceCreateImageAtIndex(source, 0, nil) else {
            throw AIServiceError("Imagem inválida ou acima dos limites: 20 MiB, 8192 por lado e 16 megapixels.")
        }
        let request = VNRecognizeTextRequest()
        request.recognitionLevel = .accurate
        request.automaticallyDetectsLanguage = true
        request.usesLanguageCorrection = true
        let rawOrientation = properties[kCGImagePropertyOrientation] as? UInt32 ?? 1
        let orientation = CGImagePropertyOrientation(rawValue: rawOrientation) ?? .up
        try VNImageRequestHandler(cgImage: image, orientation: orientation).perform([request])
        let result = (request.results ?? []).compactMap { $0.topCandidates(1).first?.string }.joined(separator: "\n")
        guard !result.isEmpty else { throw AIServiceError("Nenhum texto reconhecido nesta imagem.") }
        return result
    }
}
