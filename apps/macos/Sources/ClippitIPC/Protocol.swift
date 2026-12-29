import Foundation

public struct HistoryEntry: Decodable, Sendable, Identifiable {
    public enum ContentType: String, Decodable, Sendable {
        case text = "Text"
        case image = "Image"
    }

    public let id: Int64
    public let contentType: ContentType
    public let contentText: String?
    public let thumbnailData: [UInt8]?
    public let imageWidth: UInt32?
    public let imageHeight: UInt32?
    public let timestamp: String

    enum CodingKeys: String, CodingKey {
        case id, timestamp
        case contentType = "content_type"
        case contentText = "content_text"
        case thumbnailData = "thumbnail_data"
        case imageWidth = "image_width"
        case imageHeight = "image_height"
    }
}

enum Request: Encodable, Sendable {
    case ping
    case history(limit: Int, offset: Int)

    enum CodingKeys: String, CodingKey { case QueryHistoryMetadata }
    struct Page: Encodable { let limit: Int; let offset: Int }

    func encode(to encoder: any Encoder) throws {
        switch self {
        case .ping:
            var container = encoder.singleValueContainer()
            try container.encode("Ping")
        case let .history(limit, offset):
            var container = encoder.container(keyedBy: CodingKeys.self)
            try container.encode(Page(limit: limit, offset: offset), forKey: .QueryHistoryMetadata)
        }
    }
}

enum Response: Decodable, Sendable {
    case pong
    case history([HistoryEntry])
    case failure(String)

    enum CodingKeys: String, CodingKey { case HistoryMetadataResponse, Error }
    struct Page: Decodable { let entries: [HistoryEntry] }
    struct Failure: Decodable { let message: String }

    init(from decoder: any Decoder) throws {
        if let value = try? decoder.singleValueContainer().decode(String.self), value == "Pong" {
            self = .pong
            return
        }
        let container = try decoder.container(keyedBy: CodingKeys.self)
        if container.contains(.Error) {
            self = .failure(try container.decode(Failure.self, forKey: .Error).message)
        } else {
            self = .history(try container.decode(Page.self, forKey: .HistoryMetadataResponse).entries)
        }
    }
}
