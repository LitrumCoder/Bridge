use std::path::PathBuf;
use std::time::{Duration, Instant};

use bridge_daemon::{NodeBuilder, NodeHandle, TrustStore, TrustedPeer};
use bridge_feature_files::{Conflict, FilesConfig, FilesFeature, FilesHandle, TransferState};
use bridge_protocol::{DeviceId, FeatureId};
use bridge_transport::{DeviceIdentity, QuicOptions, QuicTransport, Transport};
use criterion::{Criterion, criterion_group, criterion_main};

const SIZE_BYTES: usize = 4 * 1024 * 1024;
const WAIT: Duration = Duration::from_secs(30);

fn start(
    identity: DeviceIdentity,
    peer: DeviceId,
    name: &str,
    config: FilesConfig,
) -> (NodeHandle, std::net::SocketAddr, DeviceId, FilesHandle) {
    let id = identity.id();
    let trust = TrustStore::new([TrustedPeer::own_device(peer)]);
    let transport = QuicTransport::bind(
        "127.0.0.1:0".parse().expect("loopback addr"),
        identity,
        trust.clone(),
        QuicOptions::default(),
    )
    .expect("bind loopback transport");
    let bridge_transport::PeerAddr::Ip(addr) = transport.local_addr().expect("local addr");
    let builder = NodeBuilder::new(name, trust);
    let post = builder.local_sender(FeatureId::FILES).into_post();
    let (link, incoming) = builder.bulk();
    let (feature, files) = FilesFeature::new(config, link, incoming, post);
    let handle = builder
        .feature(feature)
        .expect("register files feature")
        .start(transport)
        .expect("start node");
    (handle, addr, id, files)
}

fn scratch(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("bridge-bench-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).expect("create bench dir");
    d
}

fn transfer_4mb_loopback(c: &mut Criterion) {
    bridge_testkit::fine_timers();
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(4)
        .enable_all()
        .build()
        .expect("runtime");

    let dir = scratch("file-transfer");
    let src_dir = dir.join("src");
    let dl_a = dir.join("dl-a");
    let inbox = dir.join("inbox");
    std::fs::create_dir_all(&src_dir).expect("create src dir");
    let payload: Vec<u8> = (0..SIZE_BYTES)
        .map(|i| (i as u8).wrapping_mul(17).wrapping_add(3))
        .collect();
    let src_file = src_dir.join("payload.bin");
    std::fs::write(&src_file, payload).expect("write benchmark payload");

    let (a, _a_addr, a_id, fa, b, b_id, fb) = rt.block_on(async {
        let ia = DeviceIdentity::generate().expect("id a");
        let ib = DeviceIdentity::generate().expect("id b");
        let (id_a, id_b) = (ia.id(), ib.id());
        let (a, a_addr, _, fa) = start(ia, id_b, "bench-a", FilesConfig::new(dl_a));
        let mut cfg_b = FilesConfig::new(inbox);
        cfg_b.conflict = Conflict::Replace;
        let (b, b_addr, _, fb) = start(ib, id_a, "bench-b", cfg_b);
        a.dial(b_addr, id_b);
        assert!(a.wait_connected(id_b, true, WAIT).await);
        assert!(b.wait_connected(id_a, true, WAIT).await);
        (a, a_addr, id_a, fa, b, id_b, fb)
    });

    let mut group = c.benchmark_group("files");
    group.sample_size(10);
    group.measurement_time(Duration::from_secs(10));
    group.bench_function("transfer_4mb_loopback", |bench| {
        bench.iter_custom(|iters| {
            rt.block_on(async {
                let start = Instant::now();
                for _ in 0..iters {
                    let id = fa
                        .send(b_id, vec![src_file.clone()])
                        .await
                        .expect("start transfer");
                    let got = fb.wait(id, WAIT).await.expect("transfer finished");
                    assert_eq!(got.state, TransferState::Done);
                }
                start.elapsed()
            })
        })
    });
    group.finish();

    let _ = a_id;
    rt.block_on(async {
        a.shutdown().await;
        b.shutdown().await;
    });
    let _ = std::fs::remove_dir_all(&dir);
}

criterion_group!(benches, transfer_4mb_loopback);
criterion_main!(benches);
