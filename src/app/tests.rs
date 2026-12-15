use super::*;
use std::thread;
use winit::platform::windows::EventLoopBuilderExtWindows;

#[test]
#[ignore = "requires an interactive Windows desktop"]
fn native_tray_roundtrip() {
    use crate::TITLE;
    let options = eframe::NativeOptions {
        viewport: ViewportBuilder::default()
            .with_inner_size(SIZE)
            .with_decorations(false),
        event_loop_builder: Some(Box::new(|builder| {
            builder.with_any_thread(true);
        })),
        ..Default::default()
    };
    let (result, observed) = std::sync::mpsc::channel();
    crate::desktop::run(options, move |gate| {
        let tx = gate.notify().expect("tray icon");
        // Exercise the same wakeup path as the notification-area callbacks.
        thread::spawn(move || {
            let wait_for = |expected| {
                for _ in 0..50 {
                    thread::sleep(Duration::from_millis(50));
                    if let Ok(Some(hwnd)) = HWND::FindWindow(None, Some(TITLE))
                        && hwnd.IsWindowVisible() == expected
                    {
                        return true;
                    }
                }
                false
            };
            let start = wait_for(true);
            thread::sleep(Duration::from_millis(300));
            let ctx = tx.context();
            let frame = ctx.cumulative_frame_nr();
            ctx.request_repaint_after(Duration::from_millis(120));
            thread::sleep(Duration::from_millis(380));
            let refreshed = ctx.cumulative_frame_nr() > frame;
            tx.send(Action::Hide);
            let hidden = wait_for(false);
            thread::sleep(Duration::from_millis(400));
            let cpu_ms = || {
                let (_, _, kernel, user) = winsafe::HPROCESS::GetCurrentProcess()
                    .GetProcessTimes()
                    .unwrap();
                (u64::from(kernel) + u64::from(user)) / 10000
            };
            let before = cpu_ms();
            thread::sleep(Duration::from_secs(2));
            let idle_cpu = cpu_ms() - before;
            eprintln!("CPU during two seconds in tray: {idle_cpu} ms");
            tx.send(Action::Show);
            let shown = wait_for(true);
            eprintln!("Visible: {start}, hidden: {hidden}, restored: {shown}");
            let _ = result.send(([start, hidden, shown], idle_cpu, refreshed));
            tx.send(Action::Exit);
        });
    })
    .unwrap();
    let (states, idle_cpu, refreshed) = observed.recv().unwrap();
    assert!(refreshed, "delayed repaints must wake the visible window");
    assert_eq!(states, [true, true, true]);
    assert!(idle_cpu < 500, "busy loop while in tray");
}

#[test]
fn metric_formatting() {
    assert_eq!(traffic(0), "0 Б");
    assert_eq!(traffic(1536), "1,5 КБ");
    assert_eq!(traffic(7 << 30), "7,0 ГБ");
    assert_eq!(duration(Duration::from_secs(3723)), "01:02:03");
}
