import Core
import Foundation
import OpenAPIRuntime

extension AppError {
    /// From any generated operation output that isn't the success case: finds the
    /// problem+json body the server sent (every documented error carries one), or reports an
    /// undocumented status. One place instead of a `switch` per operation (IOS §4).
    public init(output: Any) {
        if let (status, problem) = Self.problem(in: output) {
            self = problem.map(AppError.init) ?? .undocumented(status)
        } else {
            self = .unexpected("output")
        }
    }

    /// Walks the enum payloads (`.conflict(Conflict)` → `body` → `.applicationProblemJson(Problem)`).
    private static func problem(in value: Any, depth: Int = 0) -> (Int, Components.Schemas.Problem?)? {
        if let p = value as? Components.Schemas.Problem { return (Int(p.status), p) }
        guard depth < 6 else { return nil }
        let mirror = Mirror(reflecting: value)
        // `.undocumented(statusCode: Int, UndocumentedPayload)`
        if mirror.displayStyle == .enum, let child = mirror.children.first, child.label == "undocumented" {
            let tuple = Mirror(reflecting: child.value).children.map(\.value)
            if let status = tuple.first as? Int { return (status, nil) }
        }
        for child in mirror.children {
            if let found = problem(in: child.value, depth: depth + 1) { return found }
        }
        return nil
    }
}

extension JSONValue {
    /// From an untyped object in a generated schema (events, battle reports, listings).
    public init(_ container: OpenAPIObjectContainer) {
        self = Self.convert(container)
    }

    public init(_ value: OpenAPIValueContainer) {
        self = Self.convert(value)
    }

    private static func convert<T: Encodable>(_ v: T) -> JSONValue {
        guard let data = try? JSONEncoder().encode(v),
              let decoded = try? JSONDecoder().decode(JSONValue.self, from: data)
        else { return .null }
        return decoded
    }
}
