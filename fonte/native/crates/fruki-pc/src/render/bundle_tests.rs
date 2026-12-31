use std::sync::Arc;
use std::sync::atomic::Ordering::SeqCst;

use windows::Win32::Graphics::Dxgi::Common::*;
use windows::core::Interface;

use super::super::testgpu::{Gpu, committed};
use super::*;

const SIZE: [u32; 2] = [5, 3];

fn a_bundle() -> &'static Bundle {
    Box::leak(Box::new(Bundle::new()))
}

fn always() -> Done {
    Box::new(|| true)
}

fn texels(seed: u8) -> Vec<u8> {
    (0..SIZE[0] * SIZE[1] * 4).map(|i| seed.wrapping_add(i as u8)).collect()
}

fn colour(gpu: &Gpu, seed: u8) -> ID3D12Resource {
    let format = DXGI_FORMAT_R8G8B8A8_UNORM;
    let texture = generate::texture(&gpu.device, &generate::plain(SIZE, format, D3D12_RESOURCE_FLAG_NONE)).unwrap();
    let from = committed(&gpu.device, D3D12_HEAP_TYPE_UPLOAD, u64::from(256 * SIZE[1]), D3D12_RESOURCE_FLAG_NONE);
    let row = 4 * SIZE[0] as usize;
    unsafe {
        let mut p = std::ptr::null_mut();
        from.Map(0, None, Some(&mut p)).unwrap();
        for (y, line) in texels(seed).chunks(row).enumerate() {
            std::ptr::copy_nonoverlapping(line.as_ptr(), p.cast::<u8>().add(256 * y), row);
        }
    }
    gpu.copy_rows(&texture, &from, format, SIZE, 256, true);
    texture
}

fn layout_turn(list: &ID3D12GraphicsCommandList7, texture: &ID3D12Resource, begins: bool) {
    let home = (D3D12_BARRIER_SYNC_ALL, D3D12_BARRIER_ACCESS_COMMON, D3D12_BARRIER_LAYOUT_COMMON);
    let written = (D3D12_BARRIER_SYNC_DEPTH_STENCIL, D3D12_BARRIER_ACCESS_DEPTH_STENCIL_WRITE, D3D12_BARRIER_LAYOUT_DEPTH_STENCIL_WRITE);
    let ((sync, access, layout), (next, wants, then)) = if begins { (home, written) } else { (written, home) };
    let one = [D3D12_TEXTURE_BARRIER {
        SyncBefore: sync,
        SyncAfter: next,
        AccessBefore: access,
        AccessAfter: wants,
        LayoutBefore: layout,
        LayoutAfter: then,
        pResource: unsafe { std::mem::transmute_copy(texture) },
        Subresources: D3D12_BARRIER_SUBRESOURCE_RANGE { IndexOrFirstMipLevel: u32::MAX, ..Default::default() },
        Flags: D3D12_TEXTURE_BARRIER_FLAG_NONE,
    }];
    let group = [D3D12_BARRIER_GROUP {
        Type: D3D12_BARRIER_TYPE_TEXTURE,
        NumBarriers: 1,
        Anonymous: D3D12_BARRIER_GROUP_0 { pTextureBarriers: one.as_ptr() },
    }];
    unsafe { list.Barrier(&group) };
}

fn depth(gpu: &Gpu, made: DXGI_FORMAT, viewed: DXGI_FORMAT, value: f32) -> ID3D12Resource {
    let texture = generate::texture(&gpu.device, &generate::plain(SIZE, made, D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL)).unwrap();
    let heap = D3D12_DESCRIPTOR_HEAP_DESC { Type: D3D12_DESCRIPTOR_HEAP_TYPE_DSV, NumDescriptors: 1, ..Default::default() };
    let view = D3D12_DEPTH_STENCIL_VIEW_DESC { Format: viewed, ViewDimension: D3D12_DSV_DIMENSION_TEXTURE2D, ..Default::default() };
    unsafe {
        let views: ID3D12DescriptorHeap = gpu.device.CreateDescriptorHeap(&heap).unwrap();
        let at = views.GetCPUDescriptorHandleForHeapStart();
        gpu.device.CreateDepthStencilView(&texture, Some(&view), at);
        gpu.run(|list| {
            layout_turn(list, &texture, true);
            list.ClearDepthStencilView(at, D3D12_CLEAR_FLAG_DEPTH, value, 0, None);
            layout_turn(list, &texture, false);
        });
    }
    texture
}

fn window_picture(gpu: &Gpu, texture: &ID3D12Resource) -> Shown {
    let mut copy = None;
    gpu.run(|list| copy = Some(unsafe { read_back(&gpu.device, list, texture) }));
    let fence: ID3D12Fence = unsafe { gpu.device.CreateFence(0, D3D12_FENCE_FLAG_NONE) }.unwrap();
    unsafe { gpu.queue.Signal(&fence, 1) }.unwrap();
    Shown { copy: copy.unwrap(), fence, n: 1, size: SIZE, format: DXGI_FORMAT_R8G8B8A8_UNORM, white: 0.0, interface: true }
}

fn wait_until_settled(bundle: &Bundle) {
    let began = std::time::Instant::now();
    while !bundle.settled() {
        assert!(began.elapsed() < std::time::Duration::from_secs(5), "the card does not come through");
        std::thread::yield_now();
    }
}

fn floats(bytes: &[u8]) -> Vec<f32> {
    bytes.chunks_exact(4).map(|w| f32::from_le_bytes(w.try_into().unwrap())).collect()
}

fn no_complaints(gpu: &Gpu) {
    let said = gpu.complaints();
    assert!(said.is_empty(), "{}", said.join(" | "));
}

#[test]
fn nothing_is_taken_when_no_bundle_is_asked_for() {
    let Some(gpu) = Gpu::get() else { return };
    let bundle = a_bundle();
    assert!((0..3 * PATIENCE).all(|_| !bundle.due()));
    assert!(bundle.upscaling(&gpu.device, SIZE, SIZE).is_none());
    assert!(bundle.settled());
}

#[test]
fn the_upscaler_s_textures_and_the_window_s_picture_come_back_as_they_were() {
    let Some(gpu) = Gpu::get() else { return };
    println!("the debug layer listens: {}", gpu.device.cast::<ID3D12InfoQueue>().is_ok());
    let color = colour(&gpu, 10);
    let flat = depth(&gpu, DXGI_FORMAT_D32_FLOAT, DXGI_FORMAT_D32_FLOAT, 0.25);
    let with_stencil = depth(&gpu, DXGI_FORMAT_R32G8X24_TYPELESS, DXGI_FORMAT_D32_FLOAT_S8X24_UINT, 0.75);
    let out = colour(&gpu, 90);
    let bundle = a_bundle();
    bundle.arm();
    let mut upscaling = bundle.upscaling(&gpu.device, SIZE, [10, 6]).expect("the first call is taken");
    assert!(bundle.upscaling(&gpu.device, SIZE, SIZE).is_none(), "one call is taken");
    gpu.run(|list| unsafe {
        upscaling.copy(list, &[("color", &color), ("depth", &flat), ("motion", &with_stencil)]);
        upscaling.copy(list, &[("output", &out)]);
    });
    upscaling.recorded(7, true, always());
    assert!(!bundle.due(), "the list has not gone to the card");
    bundle.ran(6);
    assert!(!bundle.due(), "that was another list");
    bundle.ran(7);
    assert!(bundle.due(), "the first present after it");
    bundle.shown(window_picture(&gpu, &out));
    assert!(!bundle.due(), "one picture is taken");
    wait_until_settled(bundle);
    let gathered = bundle.gather();
    assert_eq!(gathered.notes, Vec::<String>::new());
    let facts = gathered.upscaler.unwrap();
    assert_eq!((facts.render, facts.output, facts.rays), (SIZE, [10, 6], true));
    let names: Vec<_> = gathered.stages.iter().map(|s| (s.name, s.size, s.row)).collect();
    assert_eq!(names, [("color", SIZE, 20), ("depth", SIZE, 20), ("motion", SIZE, 20), ("output", SIZE, 20)]);
    assert_eq!(gathered.stages[0].bytes, texels(10));
    assert_eq!(floats(&gathered.stages[1].bytes), [0.25; 15]);
    assert_eq!(floats(&gathered.stages[2].bytes), [0.75; 15]);
    assert_eq!(gathered.stages[3].bytes, texels(90));
    let picture = gathered.picture.unwrap();
    let want: Vec<u8> = texels(90).chunks(4).flat_map(|t| t[..3].to_vec()).collect();
    assert!(matches!(&picture.pixels, Pixels::Eight(rgb) if *rgb == want));
    assert!(picture.interface);
    assert!(!bundle.due() && bundle.upscaling(&gpu.device, SIZE, SIZE).is_none(), "it is over");
    no_complaints(&gpu);
}

#[test]
fn the_upscaler_s_textures_are_copied_on_a_compute_queue_too() {
    let Some(gpu) = Gpu::get() else { return };
    let color = colour(&gpu, 3);
    let flat = depth(&gpu, DXGI_FORMAT_R32G8X24_TYPELESS, DXGI_FORMAT_D32_FLOAT_S8X24_UINT, 0.5);
    let bundle = a_bundle();
    bundle.arm();
    let mut upscaling = bundle.upscaling(&gpu.device, SIZE, SIZE).unwrap();
    let kind = D3D12_COMMAND_LIST_TYPE_COMPUTE;
    unsafe {
        let queue: ID3D12CommandQueue = gpu.device.CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC { Type: kind, ..Default::default() }).unwrap();
        let memory: ID3D12CommandAllocator = gpu.device.CreateCommandAllocator(kind).unwrap();
        let list: ID3D12GraphicsCommandList = gpu.device.CreateCommandList(0, kind, &memory, None).unwrap();
        let list: ID3D12GraphicsCommandList7 = list.cast().unwrap();
        upscaling.copy(&list, &[("color", &color), ("depth", &flat)]);
        list.Close().unwrap();
        queue.ExecuteCommandLists(&[Some(list.cast().unwrap())]);
        let fence: ID3D12Fence = gpu.device.CreateFence(0, D3D12_FENCE_FLAG_NONE).unwrap();
        queue.Signal(&fence, 1).unwrap();
        fence.SetEventOnCompletion(1, Default::default()).unwrap();
    }
    upscaling.recorded(1, false, always());
    bundle.ran(1);
    bundle.shown(window_picture(&gpu, &color));
    wait_until_settled(bundle);
    let gathered = bundle.gather();
    assert_eq!(gathered.stages.len(), 2, "{:?}", gathered.notes);
    assert_eq!(gathered.stages[0].bytes, texels(3));
    assert_eq!(floats(&gathered.stages[1].bytes), [0.5; 15]);
    no_complaints(&gpu);
}

#[test]
fn a_list_that_never_goes_to_the_card_leaves_a_note_and_no_bytes() {
    let Some(gpu) = Gpu::get() else { return };
    let color = colour(&gpu, 1);
    let bundle = a_bundle();
    bundle.arm();
    let mut upscaling = bundle.upscaling(&gpu.device, SIZE, SIZE).unwrap();
    let wasted = generate::texture(&gpu.device, &generate::plain(SIZE, DXGI_FORMAT_R8G8B8A8_UNORM, D3D12_RESOURCE_FLAG_NONE)).unwrap();
    unsafe {
        let memory: ID3D12CommandAllocator = gpu.device.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT).unwrap();
        let list: ID3D12GraphicsCommandList = gpu.device.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &memory, None).unwrap();
        let list: ID3D12GraphicsCommandList7 = list.cast().unwrap();
        upscaling.copy(&list, &[("color", &wasted)]);
        list.Close().unwrap();
    }
    upscaling.recorded(7, false, always());
    assert!((0..PATIENCE).all(|_| !bundle.due()), "the present waits for the list a while");
    assert!(bundle.due(), "and then goes without it");
    bundle.shown(window_picture(&gpu, &color));
    wait_until_settled(bundle);
    let gathered = bundle.gather();
    assert!(gathered.stages.is_empty() && gathered.picture.is_some());
    assert_eq!(gathered.notes, ["no upscaler inputs: their list never went to the card"]);
}

#[test]
fn memory_the_card_has_not_written_is_not_read_and_stays_until_it_has() {
    let Some(gpu) = Gpu::get() else { return };
    let color = colour(&gpu, 1);
    let through = Arc::new(AtomicBool::new(false));
    let bundle = a_bundle();
    bundle.arm();
    let mut upscaling = bundle.upscaling(&gpu.device, SIZE, SIZE).unwrap();
    gpu.run(|list| unsafe { upscaling.copy(list, &[("color", &color)]) });
    let done = through.clone();
    upscaling.recorded(7, false, Box::new(move || done.load(SeqCst)));
    bundle.ran(7);
    bundle.shown(window_picture(&gpu, &color));
    assert!(!bundle.settled());
    let gathered = bundle.gather();
    assert!(gathered.stages.is_empty());
    assert_eq!(gathered.notes, ["no upscaler inputs: the card was not through with their list in time"]);
    bundle.arm();
    assert_eq!(lock(&bundle.state).left.len(), 1);
    through.store(true, SeqCst);
    bundle.arm();
    assert!(lock(&bundle.state).left.is_empty());
}

#[test]
fn without_an_upscaler_the_picture_is_taken_after_a_while_and_the_zip_is_told() {
    let Some(gpu) = Gpu::get() else { return };
    let color = colour(&gpu, 1);
    let bundle = a_bundle();
    bundle.arm();
    assert!((0..PATIENCE).all(|_| !bundle.due()));
    assert!(bundle.due());
    bundle.shown(window_picture(&gpu, &color));
    assert!(bundle.upscaling(&gpu.device, SIZE, SIZE).is_none(), "a later frame's inputs are not this picture's");
    wait_until_settled(bundle);
    let gathered = bundle.gather();
    assert!(gathered.upscaler.is_none() && gathered.picture.is_some());
    assert!(gathered.notes[0].contains("DLSS and FSR were not called"), "{:?}", gathered.notes);
}

#[test]
fn a_call_that_recorded_nothing_leaves_the_next_one_to_be_taken() {
    let Some(gpu) = Gpu::get() else { return };
    let bundle = a_bundle();
    bundle.arm();
    bundle.upscaling(&gpu.device, SIZE, SIZE).unwrap().recorded(1, false, always());
    assert!(bundle.upscaling(&gpu.device, SIZE, SIZE).is_some());
}

#[test]
fn the_camera_is_told_the_way_a_scene_takes_it() {
    let (heading, pitch) = (90f32.to_radians(), 10f32.to_radians());
    let ahead = [-heading.sin() * pitch.cos(), heading.cos() * pitch.cos(), pitch.sin()];
    let back = [-ahead[0], -ahead[1], -ahead[2], 0.0];
    let eye = Eye::of([[0.0; 4], [0.0; 4], back, [1.0, 2.0, 3.0, 1.0]], 55.0);
    assert_eq!((eye.at, eye.fov), ([1.0, 2.0, 3.0], 55.0));
    assert!((eye.heading - 90.0).abs() < 1e-3 && (eye.pitch - 10.0).abs() < 1e-3, "{eye:?}");
}
