//! Read the actual DXGI backbuffer, including pixels outside the logical viewport.
use super::*;
use std::mem::ManuallyDrop;

#[test]
fn shrinking_viewport_replaces_spare_backbuffer_pixels_with_live_background() {
    let (_event_loop, mut gpu) = tests::test_gpu();
    let host = &gpu.backend;
    let mut renderer = tileink::NativeRenderer::with_context(host.context(), 160, 120).unwrap();
    let mut canvas = tileink::Canvas::new(160, 120, 1.0);
    canvas.push_rect(
        peniko::kurbo::Rect::new(0.0, 0.0, 160.0, 120.0),
        tileink::Radius::ZERO,
        peniko::Color::from_rgb8(17, 31, 53),
    );
    renderer
        .render_with_text_to_texture(
            &canvas,
            &mut tileink::TextFontSystem::new(),
            &mut tileink::TextContext::new(),
            host.image.as_ref().unwrap(),
        )
        .unwrap()
        .wait()
        .unwrap();
    unsafe {
        let destination: ID3D12Resource = host.swapchain.GetBuffer(0).unwrap();
        let commands = copy::Commands::new(&host.device).unwrap();
        let fence: ID3D12Fence = host.device.CreateFence(0, D3D12_FENCE_FLAG_NONE).unwrap();
        // Populate the whole buffer first, then shrink and change theme. A partial
        // copy alone would expose the old scene outside the new viewport.
        for (serial, size, background) in [
            (1, [160, 120], crate::Color::WHITE),
            (2, [96, 80], crate::Color::rgb(51, 102, 153)),
        ] {
            commands
                .submit(
                    &host.device,
                    &host.queue,
                    host.source.as_ref().unwrap(),
                    copy::Targets {
                        viewport: &destination,
                        background: None,
                    },
                    size,
                    background,
                )
                .unwrap();
            host.queue.Signal(&fence, serial).unwrap();
            fence
                .SetEventOnCompletion(serial, HANDLE::default())
                .unwrap();
            let pixels = read_backbuffer(host, &destination);
            for (index, &pixel) in pixels.as_chunks::<4>().0.iter().enumerate() {
                let (x, y) = (index % 160, index / 160);
                let expected = if x < size[0] as usize && y < size[1] as usize {
                    [17, 31, 53, 255]
                } else {
                    [background.r, background.g, background.b, 255]
                };
                assert_eq!(pixel, expected, "backbuffer pixel ({x}, {y})");
            }
        }
    }
    gpu.backend.check_validation().unwrap();
}

fn read_backbuffer(host: &Host, source: &ID3D12Resource) -> Vec<u8> {
    unsafe {
        let desc = source.GetDesc();
        let mut footprint = D3D12_PLACED_SUBRESOURCE_FOOTPRINT::default();
        let mut bytes = 0;
        host.device.GetCopyableFootprints(
            &desc,
            0,
            1,
            0,
            Some(&mut footprint),
            None,
            None,
            Some(&mut bytes),
        );
        let mut buffer = None;
        host.device
            .CreateCommittedResource(
                &D3D12_HEAP_PROPERTIES {
                    Type: D3D12_HEAP_TYPE_READBACK,
                    ..Default::default()
                },
                D3D12_HEAP_FLAG_NONE,
                &D3D12_RESOURCE_DESC {
                    Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
                    Width: bytes,
                    Height: 1,
                    DepthOrArraySize: 1,
                    MipLevels: 1,
                    SampleDesc: DXGI_SAMPLE_DESC {
                        Count: 1,
                        Quality: 0,
                    },
                    Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
                    ..Default::default()
                },
                D3D12_RESOURCE_STATE_COPY_DEST,
                None,
                &mut buffer,
            )
            .unwrap();
        let buffer: ID3D12Resource = buffer.unwrap();
        let allocator: ID3D12CommandAllocator = host
            .device
            .CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT)
            .unwrap();
        let list: ID3D12GraphicsCommandList = host
            .device
            .CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &allocator, None)
            .unwrap();
        copy::transition(
            &list,
            source,
            D3D12_RESOURCE_STATE_PRESENT,
            D3D12_RESOURCE_STATE_COPY_SOURCE,
        );
        let mut from = D3D12_TEXTURE_COPY_LOCATION {
            pResource: ManuallyDrop::new(Some(source.clone())),
            Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
            ..Default::default()
        };
        let mut to = D3D12_TEXTURE_COPY_LOCATION {
            pResource: ManuallyDrop::new(Some(buffer.clone())),
            Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
            Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 {
                PlacedFootprint: footprint,
            },
        };
        list.CopyTextureRegion(&to, 0, 0, 0, &from, None);
        ManuallyDrop::drop(&mut from.pResource);
        ManuallyDrop::drop(&mut to.pResource);
        copy::transition(
            &list,
            source,
            D3D12_RESOURCE_STATE_COPY_SOURCE,
            D3D12_RESOURCE_STATE_PRESENT,
        );
        list.Close().unwrap();
        host.queue
            .ExecuteCommandLists(&[Some(list.cast().unwrap())]);
        let fence: ID3D12Fence = host.device.CreateFence(0, D3D12_FENCE_FLAG_NONE).unwrap();
        host.queue.Signal(&fence, 1).unwrap();
        fence.SetEventOnCompletion(1, HANDLE::default()).unwrap();
        let mut mapped = std::ptr::null_mut();
        buffer
            .Map(
                0,
                Some(&D3D12_RANGE {
                    Begin: 0,
                    End: bytes as usize,
                }),
                Some(&mut mapped),
            )
            .unwrap();
        let rows = std::slice::from_raw_parts(mapped.cast::<u8>(), bytes as usize);
        let mut pixels = Vec::new();
        for y in 0..desc.Height as usize {
            let offset = y * footprint.Footprint.RowPitch as usize;
            pixels.extend_from_slice(&rows[offset..offset + desc.Width as usize * 4]);
        }
        buffer.Unmap(0, Some(&D3D12_RANGE::default()));
        pixels
    }
}
