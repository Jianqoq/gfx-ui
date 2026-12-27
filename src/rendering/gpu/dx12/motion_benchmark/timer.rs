//! Gate timestamp execution until the renderer has queued its work, excluding CPU recording gaps.
use super::super::*;
use windows::Win32::Foundation::{CloseHandle, WAIT_OBJECT_0};
use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject};
pub(super) struct Timer {
    queue: ID3D12CommandQueue,
    gate: ID3D12Fence,
    done: ID3D12Fence,
    serial: u64,
    frequency: u64,
    start: ID3D12GraphicsCommandList,
    end: ID3D12GraphicsCommandList,
    _allocators: [ID3D12CommandAllocator; 2],
    readback: ID3D12Resource,
    _heap: ID3D12QueryHeap,
}
impl Timer {
    pub fn new(host: &Host) -> Result<Self> {
        unsafe {
            let device = &host.device;
            let mut heap = None;
            device.CreateQueryHeap(
                &D3D12_QUERY_HEAP_DESC {
                    Type: D3D12_QUERY_HEAP_TYPE_TIMESTAMP,
                    Count: 2,
                    NodeMask: 0,
                },
                &mut heap,
            )?;
            let heap: ID3D12QueryHeap = heap.ok_or_else(|| anyhow!("timestamp heap"))?;
            let mut readback = None;
            device.CreateCommittedResource(
                &D3D12_HEAP_PROPERTIES {
                    Type: D3D12_HEAP_TYPE_READBACK,
                    ..Default::default()
                },
                D3D12_HEAP_FLAG_NONE,
                &D3D12_RESOURCE_DESC {
                    Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
                    Width: 16,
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
                &mut readback,
            )?;
            let readback: ID3D12Resource = readback.ok_or_else(|| anyhow!("timestamp readback"))?;
            let allocators: [ID3D12CommandAllocator; 2] = [
                device.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT)?,
                device.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT)?,
            ];
            let start: ID3D12GraphicsCommandList = device.CreateCommandList(
                0,
                D3D12_COMMAND_LIST_TYPE_DIRECT,
                &allocators[0],
                None,
            )?;
            start.EndQuery(&heap, D3D12_QUERY_TYPE_TIMESTAMP, 0);
            start.Close()?;
            let end: ID3D12GraphicsCommandList = device.CreateCommandList(
                0,
                D3D12_COMMAND_LIST_TYPE_DIRECT,
                &allocators[1],
                None,
            )?;
            end.EndQuery(&heap, D3D12_QUERY_TYPE_TIMESTAMP, 1);
            end.ResolveQueryData(&heap, D3D12_QUERY_TYPE_TIMESTAMP, 0, 2, &readback, 0);
            end.Close()?;
            let frequency = host.queue.GetTimestampFrequency()?;
            anyhow::ensure!(frequency > 0, "GPU timestamp frequency");
            Ok(Self {
                queue: host.queue.clone(),
                gate: device.CreateFence(0, D3D12_FENCE_FLAG_NONE)?,
                done: device.CreateFence(0, D3D12_FENCE_FLAG_NONE)?,
                serial: 0,
                frequency,
                start,
                end,
                _allocators: allocators,
                readback,
                _heap: heap,
            })
        }
    }
    pub fn begin(&mut self) -> Result<()> {
        unsafe {
            self.serial += 1;
            self.queue.Wait(&self.gate, self.serial)?;
            self.queue.ExecuteCommandLists(&[Some(self.start.cast()?)]);
            Ok(())
        }
    }
    pub fn end_ms(&self) -> Result<f64> {
        unsafe {
            self.queue.ExecuteCommandLists(&[Some(self.end.cast()?)]);
            self.queue.Signal(&self.done, self.serial)?;
            self.gate.Signal(self.serial)?;
            let event = CreateEventW(None, false, false, None)?;
            let result = (|| -> Result<()> {
                self.done.SetEventOnCompletion(self.serial, event)?;
                anyhow::ensure!(
                    WaitForSingleObject(event, 10000) == WAIT_OBJECT_0,
                    "GPU timestamp completion timeout"
                );
                Ok(())
            })();
            CloseHandle(event)?;
            result?;
            let mut pointer = std::ptr::null_mut();
            self.readback.Map(
                0,
                Some(&D3D12_RANGE { Begin: 0, End: 16 }),
                Some(&mut pointer),
            )?;
            let stamps = std::slice::from_raw_parts(pointer.cast::<u64>(), 2);
            let elapsed = stamps[1]
                .checked_sub(stamps[0])
                .ok_or_else(|| anyhow!("nonmonotonic GPU timestamps"));
            self.readback
                .Unmap(0, Some(&D3D12_RANGE { Begin: 0, End: 0 }));
            Ok(elapsed? as f64 * 1000.0 / self.frequency as f64)
        }
    }
}
impl Drop for Timer {
    fn drop(&mut self) {
        unsafe {
            let _ = self.gate.Signal(self.serial);
        }
    }
}
