import SwiftUI

// Prompts queued while the agent works. Today each is a grey row with a
// 3-line clamp and two body-size icons at its end, too small to hit and
// eating the prompt's width. A: the prompt full width, a bar of two capsule
// buttons under it. B: a tray docked over the composer, two 44pt circles
// stacked at the end. C: the prompt as a pending bubble, labelled chips
// under it. D: a header line holding the status and two 40pt glass circles,
// the prompt full width below.
// State 0 is one queued prompt; state 1 adds one already steered.

private struct QueuedSample: Identifiable {
    let id = UUID()
    var text: String
    var steered = false
    var pictures = 0
}

private enum QueueSample {
    static let first = QueuedSample(
        text: "I would actually like chorus to talk to campfire directly without a python adapter. But maybe campfire needs a small bot API first, check what it exposes."
    )
    static let steered = QueuedSample(
        text: "Also keep the VM running after the install so I can try it from my phone.",
        steered: true
    )
    static let second = QueuedSample(
        text: "When that works, write a short note in the README on how to start both.",
        pictures: 2
    )

    static func items(_ state: Int) -> [QueuedSample] {
        state == 0 ? [first] : [steered, first, second]
    }
}

private struct QueueChrome<Content: View>: View {
    var tray: AnyView?
    @ViewBuilder var content: Content

    var body: some View {
        NavigationStack {
            ScrollView {
                VStack(alignment: .leading, spacing: 14) {
                    VStack(alignment: .leading, spacing: 6) {
                        Text("I just merged a slack like app supporting campfire. Using sheprd vm install the rust version of campfire and the moonframe app.")
                            .font(.headline)
                        Text("Installing the Rust Campfire server on the VM, then the Moonframe app. The bundle script seals the app first.")
                            .font(.subheadline).foregroundStyle(.secondary)
                    }
                    content
                }
                .padding(.horizontal, 20)
                .padding(.top, 10)
            }
            .defaultScrollAnchor(.bottom)
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .principal) {
                    VStack(spacing: 0) {
                        Text("worktree-calm-cloud").font(.headline)
                        Text("Opus 5.5 · High · Bypass permissions").font(.caption).foregroundStyle(.secondary)
                    }
                }
            }
            .safeAreaInset(edge: .bottom) {
                VStack(spacing: 8) {
                    if let tray { tray }
                    RunningLine()
                    Composer()
                }
            }
        }
    }
}

private struct RunningLine: View {
    var body: some View {
        HStack(spacing: 8) {
            ProgressView().controlSize(.small)
            Text("Task: python3 scripts/bundle_seal.py").font(.subheadline.weight(.medium)).lineLimit(1)
            Spacer()
            Text("2:54").font(.subheadline.monospacedDigit()).foregroundStyle(.secondary)
        }
        .padding(.horizontal, 16).padding(.vertical, 10)
        .glassEffect(.regular, in: .capsule)
        .padding(.horizontal, 16)
    }
}

private struct StatusLabel: View {
    let item: QueuedSample

    var body: some View {
        Label(
            item.steered ? "Steering · next step" : "Queued · after this turn",
            systemImage: item.steered ? "arrow.turn.down.right" : "clock"
        )
        .font(.caption.weight(.semibold))
        .foregroundStyle(item.steered ? AnyShapeStyle(.tint) : AnyShapeStyle(.secondary))
        .lineLimit(1)
    }
}

private struct Pictures: View {
    let count: Int

    var body: some View {
        if count > 0 {
            Label("\(count) pictures", systemImage: "photo").font(.caption).foregroundStyle(.secondary)
        }
    }
}

// MARK: - Now

/// What ships today.
struct QueueNow: View {
    var state: Int

    var body: some View {
        QueueChrome {
            VStack(alignment: .leading, spacing: 6) {
                Text("Queued").font(.footnote.weight(.semibold)).foregroundStyle(.secondary)
                ForEach(QueueSample.items(state)) { item in
                    HStack(alignment: .firstTextBaseline, spacing: 8) {
                        Image(systemName: item.steered ? "arrow.turn.down.right" : "clock").foregroundStyle(.secondary)
                        Text(item.text).font(.subheadline).lineLimit(3)
                        Spacer()
                        if !item.steered {
                            Image(systemName: "arrow.up.circle.fill").foregroundStyle(.tint)
                            Image(systemName: "xmark.circle.fill").foregroundStyle(.secondary)
                        }
                    }
                    .padding(10)
                    .background(.fill.quinary, in: .rect(cornerRadius: 12))
                }
            }
        }
    }
}

// MARK: - A: action bar

/// The prompt takes the card's width; two labelled capsules sit under it.
struct QueueActionBar: View {
    var state: Int

    var body: some View {
        QueueChrome {
            VStack(spacing: 10) {
                ForEach(QueueSample.items(state)) { item in
                    VStack(alignment: .leading, spacing: 10) {
                        StatusLabel(item: item)
                        Text(item.text).font(.body).lineLimit(4)
                        Pictures(count: item.pictures)
                        if !item.steered {
                            HStack(spacing: 10) {
                                Button {} label: {
                                    Label("Steer now", systemImage: "arrow.up").font(.body.weight(.semibold))
                                        .frame(maxWidth: .infinity, minHeight: 34)
                                }
                                .buttonStyle(.glassProminent)
                                Button {} label: {
                                    Label("Remove", systemImage: "xmark").font(.body.weight(.medium))
                                        .frame(maxWidth: .infinity, minHeight: 34)
                                }
                                .buttonStyle(.glass)
                            }
                        }
                    }
                    .padding(14)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .background(.fill.quinary, in: .rect(cornerRadius: 18))
                }
            }
        }
    }
}

// MARK: - B: docked tray

/// Queued prompts leave the transcript for a tray over the composer, with
/// two 44pt circles stacked at the end of each.
struct QueueTray: View {
    var state: Int

    var body: some View {
        QueueChrome(tray: AnyView(tray)) { EmptyView() }
    }

    private var tray: some View {
        VStack(spacing: 0) {
            ForEach(Array(QueueSample.items(state).enumerated()), id: \.element.id) { index, item in
                if index > 0 { Divider().padding(.leading, 16) }
                HStack(alignment: .center, spacing: 12) {
                    VStack(alignment: .leading, spacing: 4) {
                        StatusLabel(item: item)
                        Text(item.text).font(.subheadline).lineLimit(3)
                        Pictures(count: item.pictures)
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                    if !item.steered {
                        VStack(spacing: 8) {
                            Button {} label: {
                                Image(systemName: "arrow.up").font(.title3.weight(.bold)).frame(width: 30, height: 30)
                            }
                            .buttonStyle(.glassProminent)
                            .buttonBorderShape(.circle)
                            Button {} label: {
                                Image(systemName: "xmark").font(.body.weight(.semibold)).frame(width: 30, height: 30)
                            }
                            .buttonStyle(.glass)
                            .buttonBorderShape(.circle)
                        }
                    }
                }
                .padding(.horizontal, 16).padding(.vertical, 12)
            }
        }
        .glassEffect(.regular, in: .rect(cornerRadius: 24))
        .padding(.horizontal, 16)
    }
}

// MARK: - C: pending bubble

/// The prompt reads as the person's own message not yet sent: a dashed
/// bubble on the right, with labelled chips under it.
struct QueueBubble: View {
    var state: Int

    var body: some View {
        QueueChrome {
            VStack(alignment: .trailing, spacing: 16) {
                ForEach(QueueSample.items(state)) { item in
                    VStack(alignment: .trailing, spacing: 8) {
                        VStack(alignment: .leading, spacing: 6) {
                            Text(item.text).lineLimit(5)
                            Pictures(count: item.pictures)
                        }
                        .padding(.horizontal, 14).padding(.vertical, 10)
                        .background(.tint.opacity(item.steered ? 0.18 : 0.08), in: .rect(cornerRadius: 18))
                        .overlay {
                            if !item.steered {
                                RoundedRectangle(cornerRadius: 18)
                                    .strokeBorder(.tint.opacity(0.5), style: StrokeStyle(lineWidth: 1.5, dash: [5, 4]))
                            }
                        }
                        .padding(.leading, 40)
                        HStack(spacing: 8) {
                            if item.steered { StatusLabel(item: item) }
                            if !item.steered {
                                Label("Queued", systemImage: "clock").font(.caption.weight(.semibold))
                                    .foregroundStyle(.secondary).lineLimit(1)
                                Spacer(minLength: 0)
                                Button {} label: {
                                    Label("Remove", systemImage: "xmark").font(.subheadline.weight(.medium))
                                        .lineLimit(1).fixedSize()
                                        .padding(.horizontal, 4).frame(minHeight: 30)
                                }
                                .buttonStyle(.glass)
                                Button {} label: {
                                    Label("Steer now", systemImage: "arrow.up").font(.subheadline.weight(.semibold))
                                        .lineLimit(1).fixedSize()
                                        .padding(.horizontal, 4).frame(minHeight: 30)
                                }
                                .buttonStyle(.glassProminent)
                            }
                        }
                    }
                    .frame(maxWidth: .infinity, alignment: .trailing)
                }
            }
        }
    }
}

// MARK: - D: header with circles

/// A header line holds the status and two 40pt glass circles; the prompt
/// runs the card's full width below them.
struct QueueHeader: View {
    var state: Int

    var body: some View {
        QueueChrome {
            VStack(spacing: 10) {
                ForEach(QueueSample.items(state)) { item in
                    VStack(alignment: .leading, spacing: 8) {
                        HStack(spacing: 10) {
                            StatusLabel(item: item)
                            Spacer()
                            if !item.steered {
                                Button {} label: {
                                    Image(systemName: "xmark").font(.body.weight(.semibold)).frame(width: 28, height: 28)
                                }
                                .buttonStyle(.glass)
                                .buttonBorderShape(.circle)
                                Button {} label: {
                                    Image(systemName: "arrow.up").font(.title3.weight(.bold)).frame(width: 28, height: 28)
                                }
                                .buttonStyle(.glassProminent)
                                .buttonBorderShape(.circle)
                            }
                        }
                        Text(item.text).font(.body).lineLimit(4)
                        Pictures(count: item.pictures)
                    }
                    .padding(14)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .background(.fill.quinary, in: .rect(cornerRadius: 18))
                }
            }
        }
    }
}
