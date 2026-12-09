mod controller;
mod sidebar;

use anyhow::{Context, Result};
use clap::Parser;
use controller::{Control, Controller, Operation, Outcome};
use sidebar::Sidebar;
use slint::{ComponentHandle, SharedString, Weak};
use std::{cell::RefCell, path::PathBuf, rc::Rc, thread};
use tokio::{runtime::Builder, sync::mpsc};
use ui::ControllerWindow;

#[allow(unsafe_code, reason = "Slint generates its own item vtables")]
mod ui {
    slint::include_modules!();
}

#[derive(Parser)]
#[command(version, about)]
struct Args {
    #[arg(long, env = "HATCHHOME_SOCKET", default_value_os_t = hatchhome_core::client_socket())]
    socket: PathBuf,
}

fn main() -> Result<()> {
    let args = Args::parse();
    let _telemetry = hatchhome_telemetry::init("hatchhome-desktop");
    tracing::info!(socket = %args.socket.display(), "starting desktop window");
    let window = ControllerWindow::new().context("Opening the HatchHome window")?;
    slint::set_xdg_app_id("org.hatchhome.HatchHome")
        .context("Setting the desktop application ID")?;
    let (sender, receiver) = mpsc::channel(1);
    let sidebar = Rc::new(RefCell::new(Sidebar::default()));
    sidebar.borrow().bind(&window);
    start_worker(args.socket, receiver, window.as_weak(), Rc::clone(&sidebar))?;

    window.on_toggle_group({
        let window = window.as_weak();
        let sidebar = Rc::clone(&sidebar);
        move |row| {
            if let (Some(window), Ok(row)) = (window.upgrade(), usize::try_from(row)) {
                sidebar.borrow_mut().toggle_group(&window, row);
            }
        }
    });

    let dispatch: Rc<dyn Fn(Operation)> = {
        let window = window.as_weak();
        Rc::new(move |operation| {
            let Some(window) = window.upgrade() else {
                return;
            };
            if window.get_busy() {
                return;
            }
            match sender.try_send(operation) {
                Ok(()) => {
                    window.set_busy(true);
                    set_feedback(&window, "Waiting for the controller…", false);
                }
                Err(error) => set_feedback(&window, error.to_string(), true),
            }
        })
    };

    window.on_refresh({
        let dispatch = Rc::clone(&dispatch);
        move || dispatch(Operation::Refresh)
    });

    let control = {
        let window = window.as_weak();
        let dispatch = Rc::clone(&dispatch);
        Rc::new(move |control| {
            let Some(window) = window.upgrade() else {
                return;
            };
            let operation = usize::try_from(window.get_selected_index())
                .ok()
                .and_then(|index| sidebar.borrow().target(index)?.control(control));
            if let Some(operation) = operation {
                dispatch(operation);
            }
        })
    };
    window.on_set_power({
        let control = Rc::clone(&control);
        move |on| control(Control::Power(on))
    });
    window.on_set_brightness({
        let control = Rc::clone(&control);
        move |level| {
            if let Ok(level) = u8::try_from(level) {
                control(Control::Brightness(level));
            }
        }
    });
    window.on_set_color(move |index| {
        if let Some(color) = usize::try_from(index)
            .ok()
            .and_then(|index| ["white", "red", "green", "blue"].get(index))
        {
            control(Control::Color(color));
        }
    });
    window.on_pair({
        let dispatch = Rc::clone(&dispatch);
        move |seconds| {
            if let Ok(seconds @ 0..=254) = u8::try_from(seconds) {
                dispatch(Operation::pair(seconds));
            }
        }
    });

    dispatch(Operation::Refresh);
    window.run().context("Running the HatchHome window")
}

fn start_worker(
    socket: PathBuf,
    mut receiver: mpsc::Receiver<Operation>,
    window: Weak<ControllerWindow>,
    sidebar: Rc<RefCell<Sidebar>>,
) -> Result<()> {
    let runtime = Builder::new_current_thread().enable_all().build()?;
    let (completed, mut outcomes) = mpsc::channel(1);
    slint::spawn_local(async move {
        while let Some(outcome) = outcomes.recv().await {
            let Some(window) = window.upgrade() else {
                break;
            };
            update(&window, &mut sidebar.borrow_mut(), outcome);
        }
    })
    .context("Starting the controller event listener")?;

    thread::Builder::new()
        .name("hatchhome-controller".into())
        .spawn(move || {
            let controller = Controller { socket };
            runtime.block_on(async move {
                while let Some(operation) = receiver.recv().await {
                    if completed
                        .send(controller.execute(operation).await)
                        .await
                        .is_err()
                    {
                        break;
                    }
                }
            });
        })?;
    Ok(())
}

fn update(window: &ControllerWindow, sidebar: &mut Sidebar, outcome: Outcome) {
    window.set_busy(false);
    match outcome {
        Outcome::Refreshed(status, inventory) => {
            window.set_connected(status.connected);
            window.set_connection_detail(
                format!("Channel {} · {}", status.channel, status.coordinator).into(),
            );
            match inventory {
                Ok(inventory) => {
                    window.set_inventory_ready(true);
                    sidebar.set_targets(window, inventory);
                    set_feedback(window, "Devices and groups refreshed.", false);
                }
                Err(error) => {
                    window.set_inventory_ready(false);
                    sidebar.set_targets(window, Vec::new());
                    set_feedback(window, format!("Could not load devices · {error:#}"), true);
                }
            }
        }
        Outcome::Disconnected(error) => {
            window.set_connected(false);
            window.set_inventory_ready(false);
            window.set_connection_detail("".into());
            sidebar.set_targets(window, Vec::new());
            set_feedback(window, format!("Controller unavailable · {error:#}"), true);
        }
        Outcome::Command(result) => match result {
            Ok(message) => set_feedback(window, message, false),
            Err(error) => set_feedback(window, format!("{error:#}"), true),
        },
    }
}

fn set_feedback(window: &ControllerWindow, text: impl Into<SharedString>, error: bool) {
    window.set_has_error(error);
    window.set_feedback(text.into());
}
