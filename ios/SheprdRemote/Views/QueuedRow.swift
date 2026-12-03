import SheprdRemoteCore
import SwiftUI

/// A prompt waiting for the agent, drawn as the person's own message not
/// yet sent: a dashed bubble on the right, with its status and labelled
/// buttons under it, large enough to hit without hiding the prompt.
struct QueuedRow: View {
    let queued: Queued
    let sendNow: () -> Void
    let remove: () -> Void

    var body: some View {
        VStack(alignment: .trailing, spacing: 8) {
            bubble
            // A steered prompt is already with the agent.
            if queued.steered {
                status
            } else {
                // One line when it fits; at large text sizes the buttons
                // go under the status, then under each other.
                ViewThatFits(in: .horizontal) {
                    HStack(spacing: 8) {
                        status
                        Spacer(minLength: 0)
                        removeButton
                        sendButton
                    }
                    VStack(alignment: .trailing, spacing: 8) {
                        status
                        HStack(spacing: 8) {
                            removeButton
                            sendButton
                        }
                    }
                    VStack(alignment: .trailing, spacing: 8) {
                        status
                        sendButton
                        removeButton
                    }
                }
            }
        }
        .frame(maxWidth: .infinity, alignment: .trailing)
    }

    private var removeButton: some View {
        Button(action: remove) {
            Label("Remove", systemImage: "xmark")
                .font(.subheadline.weight(.medium))
                .lineLimit(1).fixedSize()
                .padding(.horizontal, 4).frame(minHeight: 30)
        }
        .buttonStyle(.glass)
        .accessibilityLabel("Remove from the queue")
    }

    private var sendButton: some View {
        Button(action: sendNow) {
            // A held prompt waits for no turn: it starts one.
            Label(queued.held ? "Send now" : "Steer now", systemImage: "arrow.up")
                .font(.subheadline.weight(.semibold))
                .lineLimit(1).fixedSize()
                .padding(.horizontal, 4).frame(minHeight: 30)
        }
        .buttonStyle(.glassProminent)
    }

    private var bubble: some View {
        VStack(alignment: .leading, spacing: 6) {
            if !queued.text.isEmpty { Text(queued.text).lineLimit(5) }
            let pictures = queued.attachments.count
            if pictures > 0 {
                Label("\(pictures) picture\(pictures == 1 ? "" : "s")", systemImage: "photo")
                    .font(.caption).foregroundStyle(.secondary)
            }
        }
        .padding(.horizontal, 14).padding(.vertical, 10)
        .background(.tint.opacity(queued.steered ? 0.18 : 0.08), in: .rect(cornerRadius: 18))
        .overlay {
            if !queued.steered {
                RoundedRectangle(cornerRadius: 18)
                    .strokeBorder(.tint.opacity(0.5), style: StrokeStyle(lineWidth: 1.5, dash: [5, 4]))
            }
        }
        .padding(.leading, 40)
    }

    private var status: some View {
        let (title, symbol) = if queued.steered {
            ("Steering · next step", "arrow.turn.down.right")
        } else if queued.held {
            ("Held", "pause.circle")
        } else {
            ("Queued", "clock")
        }
        return Label(title, systemImage: symbol)
            .font(.caption.weight(.semibold))
            .foregroundStyle(queued.steered ? AnyShapeStyle(.tint) : AnyShapeStyle(.secondary))
            .lineLimit(1)
    }
}
