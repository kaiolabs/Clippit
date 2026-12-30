import Foundation

public struct HistoryEntry: Decodable, Sendable, Identifiable {
    public enum ContentType: String, Decodable, Sendable {
        case text = "Text"
        case image = "Image"
    }

    public let id: Int64
    public let contentType: ContentType
    public let contentText: String?
    public let contentData: [UInt8]?
    public let thumbnailData: [UInt8]?
    public let imageWidth: UInt32?
    public let imageHeight: UInt32?
    public let timestamp: String

    enum CodingKeys: String, CodingKey {
        case id, timestamp
        case contentType = "content_type"
        case contentText = "content_text"
        case contentData = "content_data"
        case thumbnailData = "thumbnail_data"
        case imageWidth = "image_width"
        case imageHeight = "image_height"
    }
}

public struct ClipboardCapture: Encodable, Sendable {
    public let text: String?
    public let imagePNG: Data?
    public let sourceApp: String
    public let sensitive: Bool
    public let own: Bool

    public init(text: String?, imagePNG: Data? = nil, sourceApp: String = "", sensitive: Bool = false, own: Bool = false) {
        self.text = text
        self.imagePNG = imagePNG
        self.sourceApp = sourceApp
        self.sensitive = sensitive
        self.own = own
    }

    enum CodingKeys: String, CodingKey {
        case text, sensitive, own
        case imagePNG = "image_png"
        case sourceApp = "source_app"
    }
}

public struct CaptureOptions: Decodable, Sendable {
    public let maxTextBytes: Int
    public let maxImageBytes: Int
    public let captureImages: Bool
    public let ignoredApps: [String]
    enum CodingKeys: String, CodingKey {
        case maxTextBytes = "max_text_bytes"
        case maxImageBytes = "max_image_bytes"
        case captureImages = "capture_images"
        case ignoredApps = "ignored_apps"
    }
}

public struct CaptureReceipt: Decodable, Sendable {
    public enum Status: String, Decodable, Sendable { case saved, ignored, duplicate }
    public let id: Int64?
    public let status: Status
}

enum Request: Encodable, Sendable {
    case ping
    case options
    case history(limit: Int, offset: Int)
    case search(query: String, limit: Int)
    case entry(id: Int64)
    case delete(id: Int64)
    case capture(ClipboardCapture)

    enum CodingKeys: String, CodingKey {
        case QueryHistoryMetadata, SearchHistoryWithLimit, GetEntryData, DeleteHistoryItem, CaptureClipboard
    }
    struct Page: Encodable { let limit: Int; let offset: Int }
    struct Search: Encodable { let query: String; let limit: Int }
    struct Item: Encodable { let id: Int64 }
    struct Capture: Encodable { let capture: ClipboardCapture }

    func encode(to encoder: any Encoder) throws {
        switch self {
        case .ping:
            var container = encoder.singleValueContainer()
            try container.encode("Ping")
        case .options:
            var container = encoder.singleValueContainer()
            try container.encode("GetCaptureOptions")
        case let .history(limit, offset):
            var container = encoder.container(keyedBy: CodingKeys.self)
            try container.encode(Page(limit: limit, offset: offset), forKey: .QueryHistoryMetadata)
        case let .search(query, limit):
            var container = encoder.container(keyedBy: CodingKeys.self)
            try container.encode(Search(query: query, limit: limit), forKey: .SearchHistoryWithLimit)
        case let .entry(id):
            var container = encoder.container(keyedBy: CodingKeys.self)
            try container.encode(Item(id: id), forKey: .GetEntryData)
        case let .delete(id):
            var container = encoder.container(keyedBy: CodingKeys.self)
            try container.encode(Item(id: id), forKey: .DeleteHistoryItem)
        case let .capture(capture):
            var container = encoder.container(keyedBy: CodingKeys.self)
            try container.encode(Capture(capture: capture), forKey: .CaptureClipboard)
        }
    }
}

enum Response: Decodable, Sendable {
    case pong, ok
    case history([HistoryEntry])
    case entry(HistoryEntry)
    case options(CaptureOptions)
    case receipt(CaptureReceipt)
    case failure(String)

    enum CodingKeys: String, CodingKey {
        case HistoryMetadataResponse, SearchHistoryWithLimitResponse, EntryDataResponse
        case CaptureOptions, CaptureResult, Error
    }
    struct Page: Decodable { let entries: [HistoryEntry] }
    struct Failure: Decodable { let message: String }
    struct Item: Decodable { let entry: HistoryEntry }

    init(from decoder: any Decoder) throws {
        if let value = try? decoder.singleValueContainer().decode(String.self) {
            if value == "Pong" { self = .pong; return }
            if value == "Ok" { self = .ok; return }
        }
        let container = try decoder.container(keyedBy: CodingKeys.self)
        if container.contains(.Error) {
            self = .failure(try container.decode(Failure.self, forKey: .Error).message)
        } else if container.contains(.HistoryMetadataResponse) {
            self = .history(try container.decode(Page.self, forKey: .HistoryMetadataResponse).entries)
        } else if container.contains(.SearchHistoryWithLimitResponse) {
            self = .history(try container.decode(Page.self, forKey: .SearchHistoryWithLimitResponse).entries)
        } else if container.contains(.EntryDataResponse) {
            self = .entry(try container.decode(Item.self, forKey: .EntryDataResponse).entry)
        } else if container.contains(.CaptureOptions) {
            self = .options(try container.decode(CaptureOptions.self, forKey: .CaptureOptions))
        } else {
            self = .receipt(try container.decode(CaptureReceipt.self, forKey: .CaptureResult))
        }
    }
}
