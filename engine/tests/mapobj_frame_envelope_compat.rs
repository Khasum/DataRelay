use datarelay_engine::mapobj::{FrameEnvelope, SendClockMetadata};

#[test]
fn legacy_frame_envelope_literal_and_destructure_compile() {
    let envelope = FrameEnvelope {
        raw_frame: vec![1, 2, 3],
        frame_id: 7,
        sample_timestamp_ns: 11,
        send_clock: SendClockMetadata {
            send_timestamp_ns: 13,
        },
    };
    let FrameEnvelope {
        raw_frame,
        frame_id,
        sample_timestamp_ns,
        send_clock,
    } = envelope;
    assert_eq!(raw_frame, vec![1, 2, 3]);
    assert_eq!(frame_id, 7);
    assert_eq!(sample_timestamp_ns, 11);
    assert_eq!(send_clock.send_timestamp_ns, 13);
}
