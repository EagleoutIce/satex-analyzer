use satex::analysis::machine::Machine;
use satex::plugins::Kernel;
use satex::project::config::Engine;

#[test]
fn the_suite_s_kernels_build() {
    if !crate::support::installed() {
        return;
    }
    let kernels = [
        (Engine::PdfTeX, Kernel::Latex),
        (Engine::XeTeX, Kernel::Latex),
        (Engine::LuaTeX, Kernel::Latex),
        (Engine::PdfTeX, Kernel::Plain),
        (Engine::XeTeX, Kernel::Plain),
        (Engine::LuaTeX, Kernel::Plain),
    ];
    // each kernel on its own thread: they share no cache file, so CI's build job waits for the slowest
    std::thread::scope(|scope| {
        for (engine, kernel) in kernels {
            std::thread::Builder::new()
                .stack_size(64 << 20)
                .spawn_scoped(scope, move || {
                    let mut cfg = crate::support::config();
                    cfg.engine = Some(engine);
                    cfg.kernel = Some(kernel);
                    let analysis = Machine::analyze("\\relax\n", None, &cfg);
                    assert!(analysis.format.is_some(), "{engine:?} {kernel:?}: no kernel format");
                })
                .expect("a kernel thread");
        }
        scope.spawn(|| {
            let mut seeded = crate::support::config();
            seeded.cache.dir = Some(crate::support::test_cache().join("seed"));
            crate::support::seed_kernel(&seeded);
        });
    });
}
