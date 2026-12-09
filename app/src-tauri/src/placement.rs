use super::*;
use std::sync::atomic::{AtomicBool, Ordering};
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Placement { pub monitor: Option<String>, #[serde(rename="x_ratio", alias="xRatio")] pub x_ratio: f64, #[serde(rename="y_ratio", alias="yRatio")] pub y_ratio: f64, pub snap: String, pub disconnected: String, pub fallback_monitor: Option<String> }
impl Default for Placement { fn default() -> Self { Self { monitor: None, x_ratio: 1., y_ratio: 0., snap: "off".into(), disconnected: "primary".into(), fallback_monitor: None } } }
pub(crate) fn settings_changed(before: &Settings, after: &Settings) -> bool {
    before.position != after.position
        || before.placement != after.placement
        || before.linux != after.linux
        || before.reserved_top != after.reserved_top
        || before.reserved_bottom != after.reserved_bottom
}
#[derive(Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Monitor { pub name: String, pub x: i32, pub y: i32, pub width: u32, pub height: u32, pub primary: bool, pub scale: f64, pub detected_top: u32, pub detected_bottom: u32, pub work_area_source: String }
pub fn pixel(ratio: f64, extent: u32, widget: u32) -> i32 { (if ratio.is_finite() { ratio.clamp(0.,1.) } else { 0. } * extent.saturating_sub(widget) as f64).round() as i32 }
pub fn ratio(pixel: i32, extent: u32, widget: u32) -> f64 { if extent <= widget { 0. } else { (pixel as f64 / (extent-widget) as f64).clamp(0.,1.) } }
pub fn snap(value: i32, available: i32, mode: &str) -> i32 {
    let value = value.clamp(0, available.max(0));
    if mode == "grid" { return ((value as f64 / 8.).round() as i32 * 8).clamp(0,available.max(0)); }
    if mode == "edges" { for line in [0, available/2, available] { if (value-line).abs() <= 12 { return line; } } }
    value
}
// GTK work areas are logical; Windows work areas and outer sizes are physical.
fn edge_margin(scale: f64) -> u32 { (8. * if scale.is_finite() {scale.max(1.)} else {1.}).ceil() as u32 }
fn inset_position(r: f64, extent: u32, widget: u32, margin: u32, mode: &str) -> i32 {
    let available=extent.saturating_sub(widget);
    let inset=margin.min(available/2) as i32;
    snap(pixel(r,extent,widget),available as i32,mode).clamp(inset,available as i32-inset)
}
#[cfg(any(windows,test))]
fn windows_inset_position(r: f64, extent: u32, outer: u32, margin: u32, mode: &str) -> i32 {
    let available=extent.saturating_sub(outer);
    let inset=margin as i32;
    snap(pixel(r,extent,outer),available as i32,mode).clamp(inset,(available as i32-inset).max(inset))
}
fn select<'a>(list: &'a [Monitor], p: &Placement) -> Option<&'a Monitor> {
    if let Some(found) = p.monitor.as_ref().and_then(|name| list.iter().find(|m| &m.name==name)) { return Some(found); }
    if p.monitor.is_some() && p.disconnected=="hide" { return None; }
    if p.disconnected=="monitor" { if let Some(found)=p.fallback_monitor.as_ref().and_then(|name|list.iter().find(|m|&m.name==name)) { return Some(found); } }
    list.iter().find(|m|m.primary).or_else(||list.first())
}
pub fn monitors(window: &tauri::WebviewWindow) -> Vec<Monitor> {
    #[cfg(target_os="linux")] { let _=window; linux::placement_monitors() }
    #[cfg(not(target_os="linux"))] {
        let primary=window.primary_monitor().ok().flatten();
        window.available_monitors().unwrap_or_default().iter().map(|m| { let a=m.work_area(); Monitor { name:m.name().cloned().unwrap_or_default(),x:a.position.x,y:a.position.y,width:a.size.width,height:a.size.height,scale:m.scale_factor(),detected_top:(a.position.y-m.position().y).max(0) as u32,detected_bottom:(m.position().y+m.size().height as i32-a.position.y-a.size.height as i32).max(0) as u32,work_area_source:"system".into(),primary:primary.as_ref().map(|p|p.position()==m.position()).unwrap_or(false) } }).collect()
    }
}
fn apply_reservations(m: &mut Monitor, settings: &Settings) {
    #[cfg(target_os="linux")] let unit=1.;
    #[cfg(not(target_os="linux"))] let unit=m.scale;
    let full_height=m.height+m.detected_top+m.detected_bottom;
    let top=settings.reserved_top.map(|n|(n.min(1000) as f64*unit).round() as i32).unwrap_or(m.detected_top as i32).min(full_height.saturating_sub(1) as i32);
    let bottom=settings.reserved_bottom.map(|n|(n.min(1000) as f64*unit).round() as i32).unwrap_or(m.detected_bottom as i32).min(full_height as i32-top-1);
    let delta=top-m.detected_top as i32;
    m.y+=delta;
    m.height=(m.height as i32-delta-bottom+m.detected_bottom as i32).max(1) as u32;
}
pub(crate) fn configured_monitors(window: &tauri::WebviewWindow, settings: &Settings) -> Vec<Monitor> {
    let mut list=monitors(window);
    for monitor in &mut list {apply_reservations(monitor,settings);}
    list
}
#[tauri::command]
pub async fn get_placement_monitors(window: tauri::WebviewWindow, widget_id: Option<String>) -> Result<Value,String> {
    let window=widgets::command_window(window, widget_id.as_deref())?;
    let (tx,rx)=std::sync::mpsc::channel(); let target=window.clone();
    window.run_on_main_thread(move || { let size=widget_size(&target); let _=tx.send(json!({"monitors":monitors(&target),"widgetWidth":size.0,"widgetHeight":size.1,"layerShell":is_layered(target.label())})); }).map_err(|e|e.to_string())?;
    rx.recv().map_err(|e|e.to_string())
}
fn is_layered(label: &str) -> bool { #[cfg(target_os="linux")] {linux::layered(label)} #[cfg(not(target_os="linux"))] {false} }
fn widget_size(window: &tauri::WebviewWindow) -> (u32,u32) {
    #[cfg(target_os="linux")] { use gtk::prelude::*; if let Ok(gtk)=window.gtk_window() { let (w,h)=gtk.size_request(); return (if linux::layered(window.label()) {w.max(1)} else {gtk.allocated_width().max(1)} as u32,if linux::layered(window.label()) {h.max(1)} else {gtk.allocated_height().max(1)} as u32); } }
    window.outer_size().map(|s|(s.width,s.height)).unwrap_or((340,640))
}
pub(crate) fn selected<'a>(list: &'a [Monitor], settings: &Settings) -> Option<&'a Monitor> {
    let mut p=settings.placement.clone();
    #[cfg(target_os="linux")] if p.monitor.is_none() { match &settings.linux.monitor { Some(linux::MonitorSelection::Name(name))=>p.monitor=Some(name.clone()), Some(linux::MonitorSelection::Index(index))=>p.monitor=usize::try_from(*index).ok().and_then(|i|list.get(i)).map(|m|m.name.clone()), _=>() } }
    select(list,&p)
}
#[cfg(any(windows,test))]
fn windows_size(inner: (u32,u32), frame: (u32,u32), extent: (u32,u32), margin: u32) -> ((u32,u32),(u32,u32)) {
    let clipped_inner=(inner.0.min(extent.0.saturating_sub(2*margin).max(1)),inner.1.min(extent.1.saturating_sub(2*margin).max(1)));
    let outer=(clipped_inner.0.saturating_add(frame.0),clipped_inner.1.saturating_add(frame.1));
    (outer,clipped_inner)
}
#[cfg(windows)]
fn window_frame(window: &tauri::WebviewWindow) -> Result<(u32,u32),String> {
    let outer=window.outer_size().map_err(|e|e.to_string())?;
    let inner=window.inner_size().map_err(|e|e.to_string())?;
    Ok((outer.width.saturating_sub(inner.width),outer.height.saturating_sub(inner.height)))
}
pub fn resize(window: &tauri::WebviewWindow, settings: &Settings, width: u32, height: u32) -> Result<(),String> {
    // Capture the frame before set_size: Windows can still report the previous size afterward.
    #[cfg(windows)] let frame=window_frame(window)?;
    let size=tauri::PhysicalSize::new(width,height);
    #[cfg(target_os="linux")]
    let logical=size.to_logical::<u32>(window.scale_factor().map_err(|e|e.to_string())?);
    #[cfg(not(target_os="linux"))]
    window.set_size(size).map_err(|e|e.to_string())?;
    #[cfg(windows)] { apply_size(window,settings,Some(((width,height),frame))) }
    #[cfg(target_os="linux")] { apply_size(window,settings,Some(logical)) }
    #[cfg(not(any(windows,target_os="linux")))] { apply(window,settings) }
}
pub fn apply(window: &tauri::WebviewWindow, settings: &Settings) -> Result<(),String> {
    apply_size(window,settings,#[cfg(any(windows,target_os="linux"))] None)
}
fn apply_size(window: &tauri::WebviewWindow, settings: &Settings, #[cfg(windows)] requested: Option<((u32,u32),(u32,u32))>, #[cfg(target_os="linux")] requested: Option<tauri::LogicalSize<u32>>) -> Result<(),String> {
    if crate::tray::widget_hidden() { return window.hide().map_err(|error| error.to_string()); }
    let list=configured_monitors(window,settings);
    let p=&settings.placement;
    let Some(monitor)=selected(&list,settings) else { return window.hide().map_err(|e|e.to_string()); };
    #[cfg(target_os="linux")]
    if linux::recreate_layer(window.label(), true) { return Ok(()); }
    #[cfg(target_os="linux")]
    let (width,height)=requested.map_or_else(||widget_size(window), |size|(size.width.max(1),size.height.max(1)));
    #[cfg(not(any(windows,target_os="linux")))] let (width,height)=widget_size(window);
    #[cfg(windows)] let ((width,height),frame)=match requested {
        Some((inner,frame))=>((inner.0.saturating_add(frame.0),inner.1.saturating_add(frame.1)),frame),
        None=>(widget_size(window),window_frame(window)?),
    };
    #[cfg(target_os="linux")] let margin=edge_margin(1.);
    #[cfg(not(target_os="linux"))] let margin=edge_margin(monitor.scale);
    #[cfg(target_os="linux")] let margin=if settings.position!="Free" {margin.max(settings.linux.margin.clamp(0,64) as u32)} else {margin};
    #[cfg(not(windows))]
    let clipped=(width.min(monitor.width.saturating_sub(2*margin).max(1)),height.min(monitor.height.saturating_sub(2*margin).max(1)));
    #[cfg(windows)] let (clipped,clipped_inner)=windows_size((width.saturating_sub(frame.0),height.saturating_sub(frame.1)),frame,(monitor.width,monitor.height),margin);
    // GTK allocation can lag behind a resize. Use the same logical size for sizing and placement.
    #[cfg(target_os="linux")]
    if requested.is_some() || clipped!=(width,height) {
        use gtk::prelude::*;
        let gtk=window.gtk_window().map_err(|e|e.to_string())?;
        if linux::layered(window.label()) { gtk.set_size_request(clipped.0 as i32,clipped.1 as i32); }
        else { gtk.resize(clipped.0 as i32,clipped.1 as i32); }
    }
    #[cfg(not(target_os="linux"))]
    if clipped!=(width,height) {
        #[cfg(windows)] {window.set_size(tauri::PhysicalSize::new(clipped_inner.0,clipped_inner.1)).map_err(|e|e.to_string())?;}
        #[cfg(not(any(target_os="linux",windows)))] {let _=window.set_size(tauri::PhysicalSize::new(clipped.0,clipped.1));}
    }
    let (width,height)=clipped;
    let (xr,yr)=if settings.position=="Free" { (p.x_ratio,p.y_ratio) } else { (if settings.position.ends_with("left") {0.} else {1.},if settings.position.starts_with("Top") {0.} else {1.}) };
    #[cfg(windows)] let x=windows_inset_position(xr,monitor.width,width,margin,&p.snap);
    #[cfg(windows)] let y=windows_inset_position(yr,monitor.height,height,margin,&p.snap);
    #[cfg(not(windows))] let x=inset_position(xr,monitor.width,width,margin,&p.snap);
    #[cfg(not(windows))] let y=inset_position(yr,monitor.height,height,margin,&p.snap);
    #[cfg(target_os="linux")] {
        if !linux::layered(window.label()) {
            let mut options = settings.linux.clone();
            if window.label() != widgets::MAIN_ID { options.monitor = p.monitor.clone().map(linux::MonitorSelection::Name); }
            linux::apply(window, &options, &settings.position);
        }
        if linux::layered(window.label()) { linux::place(window,&settings.linux,&monitor.name,monitor.x+x,monitor.y+y); if !window.is_visible().unwrap_or(false) { let _=window.show(); } return Ok(()); }
    }
    #[cfg(target_os="linux")] { use gtk::prelude::*; if let Ok(gtk)=window.gtk_window() { let desired=(monitor.x+x,monitor.y+y); if requested.is_some() || gtk.position()!=desired { gtk.move_(desired.0,desired.1); } if !window.is_visible().unwrap_or(false) {let _=window.show();} return Ok(()); } }
    let desired=tauri::PhysicalPosition::new(monitor.x+x,monitor.y+y);
    if window.outer_position().ok()!=Some(desired) { window.set_position(desired).map_err(|e|e.to_string())?; }
    if !window.is_visible().unwrap_or(false) { let _=window.show(); }
    Ok(())
}
fn captured_placement(
    list: &[Monitor],
    (x, y): (i32, i32),
    (width, height): (u32, u32),
    placement: Placement,
) -> Result<Placement, &'static str> {
    let monitor = list.iter().find(|m| {
        x >= m.x && x < m.x + m.width as i32 && y >= m.y && y < m.y + m.height as i32
    }).ok_or("Monitor unavailable")?;
    Ok(Placement {
        monitor: Some(monitor.name.clone()),
        x_ratio: ratio(x - monitor.x, monitor.width, width),
        y_ratio: ratio(y - monitor.y, monitor.height, height),
        ..placement
    })
}

#[tauri::command]
pub async fn capture_position(window: tauri::WebviewWindow, widget_id: Option<String>) -> Result<Placement,String> {
    let window=widgets::command_window(window, widget_id.as_deref())?;
    let (tx,rx)=std::sync::mpsc::channel(); let target=window.clone();
    window.run_on_main_thread(move || {
        let result=(|| { #[cfg(not(target_os="linux"))] let position=target.outer_position().map_err(|e|e.to_string())?;
            #[cfg(target_os="linux")] let position={use gtk::prelude::*;let gtk=target.gtk_window().map_err(|e|e.to_string())?;let (x,y)=gtk.position();tauri::PhysicalPosition::new(x,y)};
            let size = widget_size(&target);
            let settings = settings_window::current_for(target.label());
            let list = configured_monitors(&target, &settings);
            captured_placement(&list, (position.x, position.y), size, settings.placement)
                .map_err(str::to_owned)
        })(); let _=tx.send(result);
    }).map_err(|e|e.to_string())?;
    rx.recv().map_err(|e|e.to_string())?
}
static PENDING: AtomicBool=AtomicBool::new(false);
pub fn monitor_changed(app: tauri::AppHandle) {
    if PENDING.swap(true,Ordering::Relaxed) { return; }
    thread::spawn(move || { thread::sleep(Duration::from_millis(400)); let target=app.clone();
        let _=app.run_on_main_thread(move || { PENDING.store(false,Ordering::Relaxed); if std::env::var_os("AI_USAGE_SETTINGS_SOAK_CYCLES").is_some() {eprintln!("monitor-soak-applied");} #[cfg(target_os="linux")] linux::invalidate_placement(); for (label,w) in target.webview_windows() { if widgets::id_from_label(&label).and_then(|id| widgets::effective(&settings_window::current(),id)).is_ok() { if let Err(error)=apply(&w,&settings_window::current_for(&label)) { eprintln!("Widget placement failed ({label}): {error}"); } } } widgets::sync(target.clone()); let _=target.emit("monitors-changed",()); });
    });
}
pub fn watch(app: tauri::AppHandle) {
    #[cfg(windows)] windows_events::watch(app.clone());
    #[cfg(target_os="linux")] linux::watch_monitors(app.clone());
    for (label,w) in app.webview_windows() { if widgets::id_from_label(&label).is_ok() { let _=apply(&w,&settings_window::current_for(&label)); } }
}
#[cfg(test)] mod tests {
    use super::*;
    fn monitor(name:&str,primary:bool)->Monitor {Monitor{name:name.into(),x:0,y:0,width:1920,height:1080,primary,scale:1.,..Default::default()}}
    #[test]
    fn size_previews_leave_placement_to_resize() {
        let medium = Settings { size_preset: Some("Medium".into()), ..Default::default() };
        let large = Settings { size_preset: Some("Large".into()), scale: 120., ..medium.clone() };
        assert!(!settings_changed(&medium, &large));
        assert!(!settings_changed(&large, &large));
        assert!(settings_changed(&large, &Settings { position: "Bottom left".into(), ..large.clone() }));
        assert!(settings_changed(&large, &Settings { reserved_top: Some(20), ..large.clone() }));
        assert!(settings_changed(&large, &Settings {
            placement: Placement { monitor: Some("Side".into()), ..large.placement.clone() },
            ..large.clone()
        }));
        #[cfg(target_os = "linux")]
        assert!(settings_changed(&large, &Settings {
            linux: linux::Options { margin: 20, ..large.linux.clone() },
            ..large.clone()
        }));
    }

    #[test]
    fn capture_uses_negative_monitor_origin_and_exclusive_seam() {
        let list = [
            Monitor { x: -1200, y: -40, width: 1200, height: 900, ..monitor("Side", false) },
            monitor("Main", true),
        ];
        let previous = Placement {
            snap: "grid".into(),
            disconnected: "monitor".into(),
            fallback_monitor: Some("Main".into()),
            ..Placement::default()
        };
        let captured = captured_placement(&list, (-700, 110), (200, 300), previous.clone()).unwrap();
        assert_eq!(captured.monitor.as_deref(), Some("Side"));
        assert_eq!((captured.x_ratio, captured.y_ratio), (0.5, 0.25));
        assert_eq!(captured.snap, previous.snap);
        assert_eq!(captured.disconnected, previous.disconnected);
        assert_eq!(captured.fallback_monitor, previous.fallback_monitor);

        let seam = captured_placement(&list, (0, 110), (200, 300), previous).unwrap();
        assert_eq!(seam.monitor.as_deref(), Some("Main"));
        assert_eq!(seam.x_ratio, 0.0);
    }

    #[test]
    fn capture_rejects_window_origins_outside_all_work_areas() {
        let list = [
            Monitor { x: -1200, y: 32, width: 1200, height: 768, ..monitor("Side", false) },
            monitor("Main", true),
        ];
        for origin in [(-1201, 100), (-1, 31), (-1, 800), (1920, 100), (100, 1080)] {
            let result = captured_placement(&list, origin, (200, 300), Placement::default());
            assert_eq!(result.unwrap_err(), "Monitor unavailable");
        }
    }

    #[test] fn windows_requested_size_includes_frame_and_clips_inner_size() {
        let (outer,inner)=windows_size((474,800),(18,10),(1920,1080),10);
        assert_eq!(outer,(492,810));
        assert_eq!(inner,(474,800));
        assert_eq!(windows_inset_position(1.,1920,outer.0,10,"off"),1418);
        let (outer,inner)=windows_size((1900,1100),(18,10),(1920,1080),10);
        assert_eq!(inner,(1900,1060));
        assert_eq!(outer,(1918,1070));
        assert_eq!(windows_inset_position(1.,1920,outer.0,10,"off"),10);
        assert_eq!(inner.0+18,outer.0);
        assert_eq!(inner.1+10,outer.1);
    }
    #[test]
    fn laptop_layer_surface_stays_inside_panel_workarea() {
        // 1536x960 output, 34px top panel, GTK logical units at DPI 1.
        let (work_width,work_height,margin)=(1536u32,926u32,12u32);
        for scale in [0.615_f64,0.82,1.025,1.64,2.05] {
            let effective=scale.min((work_height-2*margin) as f64/946.);
            let width=(340.*effective).round() as u32;
            let height=(946.*effective).ceil() as u32;
            for ratio in [0.,0.5,1.] {
                let x=inset_position(ratio,work_width,width,margin,"off");
                let y=inset_position(ratio,work_height,height,margin,"off");
                assert!(x>=margin as i32 && x+width as i32<=1524);
                assert!(34+y>=46 && 34+y+height as i32<=948);
            }
        }
    }
    #[test] fn reservations_replace_detected_edges_and_remain_inside_output() {
        for top in [None,Some(0),Some(46),Some(1000)] {for bottom in [None,Some(0),Some(10),Some(1000)] {
            let mut m=monitor("fixture",true);m.y=34;m.height=926;m.detected_top=34;
            let s=Settings {reserved_top:top,reserved_bottom:bottom,..Default::default()};
            apply_reservations(&mut m,&s);
            assert!(m.y>=0 && m.y+m.height as i32<=960);
            if top==Some(0) && bottom==Some(0) {assert_eq!(m.height,960);}
        }}
    }
    #[test] fn screen_settings_roundtrip_without_changing_legacy_defaults() {
        let old:Settings=serde_json::from_str("{}").unwrap();assert_eq!(old.size_mode,"fixed");
        let value=serde_json::json!({"sizeMode":"screen","fitFraction":0.75,"fitFineTune":82.0,"reservedTop":0,"reservedBottom":null});
        let s:Settings=serde_json::from_value(value.clone()).unwrap();let encoded=serde_json::to_value(s).unwrap();
        for key in ["sizeMode","fitFraction","fitFineTune","reservedTop","reservedBottom"] {assert_eq!(encoded[key],value[key]);}
    }
    #[test] fn ratios_clip_and_roundtrip() { for r in [0.,0.25,0.5,1.] {assert!((ratio(pixel(r,1920,340),1920,340)-r).abs()<0.001);} assert_eq!(pixel(2.,100,20),80);assert_eq!(pixel(-1.,100,20),0);assert_eq!(pixel(f64::NAN,100,20),0);assert_eq!(pixel(0.5,100,200),0);assert_eq!(ratio(99,100,200),0.); }
    #[test] fn growing_height_keeps_bottom_inside_workarea() {
        // 1536x960 logical output, 40 px top panel, scale 90%.
        let panel=40; let area=960-panel;
        let initial=(640.0_f64*0.9).round() as u32;
        let grown=(730.0_f64*0.9).round() as u32;
        let first=pixel(1.0,area,initial);
        let next=pixel(1.0,area,grown);
        assert!(next<first);
        assert_eq!(next+grown as i32,area as i32);
        assert_eq!(panel as i32+next+grown as i32,960);
        for height in [initial,grown,area,area+100] {
            let clipped=height.min(area);
            assert_eq!(panel as i32+pixel(1.0,area,clipped)+clipped as i32,960);
        }
    }
    #[test] fn every_shape_keeps_eight_logical_pixels_at_edges() {
        for scale in [1.,1.25,1.5,2.] {
            let margin=edge_margin(scale);
            for (w,h) in [(340,640),(640,340),(340,340),(480,120)] {
                for (extent,size) in [(1920,w),(1080,h),(200,w)] {
                    let size=size.min(extent-2*margin);
                    for mode in ["off","grid","edges"] {
                        for r in [0.,0.25,0.5,1.,-1.,2.,f64::NAN] {
                            let p=inset_position(r,extent,size,margin,mode);
                            assert!(p>=margin as i32);
                            assert!(p+size as i32<=extent as i32-margin as i32);
                        }
                        assert_eq!(inset_position(0.,extent,size,margin,mode),margin as i32);
                        assert_eq!(inset_position(1.,extent,size,margin,mode), (extent-size-margin) as i32);
                    }
                }
            }
        }
    }
    #[test] fn snapping() {assert_eq!(snap(9,100,"edges"),0);assert_eq!(snap(46,100,"edges"),50);assert_eq!(snap(94,100,"edges"),100);assert_eq!(snap(46,100,"off"),46);assert_eq!(snap(46,100,"grid"),48);assert_eq!(snap(100,99,"grid"),96);}
    #[test] fn missing_monitor_returns_and_falls_back() {let list=vec![monitor("A",true),monitor("B",false)]; let mut p=Placement{monitor:Some("gone".into()),..Default::default()}; assert_eq!(select(&list,&p).unwrap().name,"A");p.disconnected="monitor".into();p.fallback_monitor=Some("B".into());assert_eq!(select(&list,&p).unwrap().name,"B");p.disconnected="hide".into();assert!(select(&list,&p).is_none());p.monitor=Some("B".into());assert_eq!(select(&list,&p).unwrap().name,"B");}
    #[test]
    fn additional_widget_hides_until_its_monitor_returns_without_fallback() {
        let root: Settings = serde_json::from_value(json!({"widgets":[{
            "id":"side", "name":"Synthetic", "placement":{"monitor":"B","disconnected":"monitor","fallbackMonitor":"A","x_ratio":0.25,"y_ratio":0.75}
        }]})).unwrap();
        let settings = widgets::effective(&root, "side").unwrap();
        let connected = vec![monitor("A",true), monitor("B",false)];
        let disconnected = vec![monitor("A",true)];
        for _ in 0..10 {
            assert_eq!(selected(&connected, &settings).map(|m|m.name.as_str()), Some("B"));
            assert!(selected(&disconnected, &settings).is_none());
            assert!(selected(&[], &settings).is_none());
            assert_eq!(settings.placement.x_ratio,0.25);
            assert_eq!(settings.placement.y_ratio,0.75);
        }
        assert_eq!(selected(&disconnected, &Settings::default()).unwrap().name,"A");
    }
    #[test] fn position_schema_roundtrip() {let p:Placement=serde_json::from_str(r#"{"monitor":"Synthetic","x_ratio":0.25,"y_ratio":0.75}"#).unwrap();assert_eq!(p.x_ratio,0.25);let value=serde_json::to_value(p).unwrap();assert_eq!(value["y_ratio"],0.75);assert!(value.get("xRatio").is_none());let alias:Placement=serde_json::from_str(r#"{"xRatio":0.5}"#).unwrap();assert_eq!(alias.x_ratio,0.5);}
    #[test] fn old_settings_keep_corner() {let s:Settings=serde_json::from_str(r#"{"position":"Bottom left"}"#).unwrap();assert_eq!(s.position,"Bottom left");assert!(s.lock_position);assert!(s.placement.monitor.is_none());assert_eq!(s.placement.disconnected,"primary");}
}

#[cfg(windows)]
mod windows_events {
    use super::*;
    use windows_sys::Win32::{Foundation::{HWND,LPARAM,LRESULT,WPARAM},UI::{Shell::{DefSubclassProc,RemoveWindowSubclass,SetWindowSubclass},WindowsAndMessaging::{ShowWindow,SW_SHOWNOACTIVATE,WM_DISPLAYCHANGE,WM_DPICHANGED,WM_NCDESTROY,WM_SETTINGCHANGE}}};
    const ID: usize=0x415550;
    // Windows 11 minimizes windows on a disconnected monitor, sometimes after the display event.
    fn restore_minimized(app: tauri::AppHandle) {
        thread::spawn(move || for delay in [800,2200] {
            thread::sleep(Duration::from_millis(delay));
            let target=app.clone();
            let _=app.run_on_main_thread(move || {
                let mut restored=false;
                for (label,window) in target.webview_windows() {
                    if widgets::id_from_label(&label).is_err() || !window.is_minimized().unwrap_or(false) || !window.is_visible().unwrap_or(false) {continue;}
                    let settings=settings_window::current_for(&label);
                    if selected(&configured_monitors(&window,&settings),&settings).is_none() {continue;}
                    if let Ok(hwnd)=window.hwnd() {unsafe {ShowWindow(hwnd.0 as HWND,SW_SHOWNOACTIVATE);} restored=true;}
                }
                if restored {monitor_changed(target.clone());}
            });
        });
    }
    unsafe extern "system" fn procedure(hwnd: HWND,message:u32,wparam:WPARAM,lparam:LPARAM,id:usize,data:usize)->LRESULT {
        if message==WM_DISPLAYCHANGE || message==WM_DPICHANGED || (message==WM_SETTINGCHANGE && wparam==0x002f) { monitor_changed((*(data as *const tauri::AppHandle)).clone()); }
        if message==WM_DISPLAYCHANGE { restore_minimized((*(data as *const tauri::AppHandle)).clone()); }
        if message==WM_NCDESTROY { RemoveWindowSubclass(hwnd,Some(procedure),id); drop(Box::from_raw(data as *mut tauri::AppHandle)); }
        DefSubclassProc(hwnd,message,wparam,lparam)
    }
    pub fn watch(app:tauri::AppHandle) {
        if let Some(window)=app.get_webview_window("main") { if let Ok(hwnd)=window.hwnd() {unsafe { let data=Box::into_raw(Box::new(app)); if SetWindowSubclass(hwnd.0 as HWND,Some(procedure),ID,data as usize)==0 {drop(Box::from_raw(data));} }} }
    }
}
