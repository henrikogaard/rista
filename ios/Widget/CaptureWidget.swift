import SwiftUI
import WidgetKit

private struct CaptureEntry: TimelineEntry { let date = Date() }

private struct Provider: TimelineProvider {
    func placeholder(in context: Context) -> CaptureEntry { CaptureEntry() }
    func getSnapshot(in context: Context, completion: @escaping (CaptureEntry) -> Void) { completion(CaptureEntry()) }
    func getTimeline(in context: Context, completion: @escaping (Timeline<CaptureEntry>) -> Void) {
        completion(Timeline(entries: [CaptureEntry()], policy: .never))
    }
}

@main
struct CaptureWidget: Widget {
    var body: some WidgetConfiguration {
        StaticConfiguration(kind: "RistaCapture", provider: Provider()) { _ in
            VStack(alignment: .leading) {
                Image(systemName: "square.and.pencil").font(.title)
                Spacer()
                Text("Capture").font(.headline)
                Text("Rísta Inbox").font(.caption).foregroundStyle(.secondary)
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .accessibilityElement(children: .combine)
            .widgetURL(URL(string: "rista-mobile://capture"))
            .containerBackground(.background, for: .widget)
        }
        .configurationDisplayName("Inbox capture")
        .description("Write a thought and choose where to save it.")
        .supportedFamilies([.systemSmall])
    }
}
