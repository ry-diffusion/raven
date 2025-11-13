use std::{collections::HashMap, fs};

use color_eyre::eyre::Context;
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::System::Threading::{
    GetProcessAffinityMask, OpenProcess, PROCESS_QUERY_INFORMATION, PROCESS_SET_INFORMATION,
    SetProcessAffinityMask,
};
use windows::Win32::System::{
    Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, PROCESSENTRY32, Process32First, Process32Next, TH32CS_SNAPPROCESS,
    },
    SystemInformation::{GetSystemCpuSetInformation, SYSTEM_CPU_SET_INFORMATION},
};

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, PartialEq, Eq)]
pub enum CoreType {
    Performance,
    Efficiency,
}

pub struct Process {
    pub name: String,
    pub pid: u32,
    pub using_cores: Vec<CoreType>,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Config {
    pub targets: HashMap<String, Vec<CoreType>>,
}

pub struct CpuCore {
    pub id: u32,
    pub logical_processor_index: u8,
    pub core_type: CoreType,
}

fn get_process_affinity(pid: u32) -> color_eyre::Result<usize> {
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_INFORMATION, false, pid)?;

        let mut process_mask: usize = 0;
        let mut system_mask: usize = 0;

        GetProcessAffinityMask(handle, &mut process_mask, &mut system_mask)?;
        CloseHandle(handle)?;

        Ok(process_mask)
    }
}

fn set_process_affinity(pid: u32, mask: usize) -> color_eyre::Result<()> {
    unsafe {
        let handle = OpenProcess(PROCESS_SET_INFORMATION, false, pid)?;

        SetProcessAffinityMask(handle, mask)?;
        CloseHandle(handle)?;
        Ok(())
    }
}

fn scan_processes(cpus: &[CpuCore]) -> color_eyre::Result<Vec<Process>> {
    let mut processes = Vec::new();

    unsafe {
        // Create a snapshot of all processes
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0)?;

        let mut entry = PROCESSENTRY32 {
            dwSize: std::mem::size_of::<PROCESSENTRY32>() as u32,
            ..Default::default()
        };

        // Get the first process
        if Process32First(snapshot, &mut entry).is_ok() {
            loop {
                // Convert the process name from wide string to String
                let exe_name = String::from_utf16_lossy(
                    &entry
                        .szExeFile
                        .iter()
                        .take_while(|&&c| c != 0)
                        .map(|&c| c as u16)
                        .collect::<Vec<u16>>(),
                );

                let mut using_cores = vec![];
                if let Ok(affinity_mask) = get_process_affinity(entry.th32ProcessID) {
                    for cpu in cpus {
                        if (affinity_mask & (1 << cpu.logical_processor_index)) != 0 {
                            using_cores.push(cpu.core_type.clone());
                        }
                    }
                }

                if !exe_name.is_empty() {
                    processes.push(Process {
                        name: exe_name,
                        pid: entry.th32ProcessID,
                        using_cores,
                    });
                }

                // Move to the next process
                if Process32Next(snapshot, &mut entry).is_err() {
                    break;
                }
            }
        }

        // Clean up the snapshot handle
        let _ = CloseHandle(snapshot);
    }

    Ok(processes)
}

fn scan_cpu_cores() -> Vec<CpuCore> {
    let mut cpus = vec![];

    unsafe {
        let mut size = 0;
        let _ = GetSystemCpuSetInformation(None, 0, &mut size, None, None);

        let mut buffer = vec![0u8; size as usize];

        // Segundo: obter as informações reais
        if GetSystemCpuSetInformation(
            Some(buffer.as_mut_ptr() as *mut SYSTEM_CPU_SET_INFORMATION),
            size,
            &mut size,
            None, // HANDLE (None = processo atual)
            None, // Flags
        )
        .as_bool()
        {
            let mut offset = 0;
            while offset < size as usize {
                let info_ptr = buffer[offset..].as_ptr() as *const SYSTEM_CPU_SET_INFORMATION;
                let info = &*info_ptr;

                let cpu_id = info.Anonymous.CpuSet.Id;
                let cpu_idx = info.Anonymous.CpuSet.LogicalProcessorIndex;
                let eff_class = info.Anonymous.CpuSet.EfficiencyClass;

                cpus.push(CpuCore {
                    id: cpu_id,
                    logical_processor_index: cpu_idx,
                    core_type: if eff_class != 0 {
                        CoreType::Performance
                    } else {
                        CoreType::Efficiency
                    },
                });

                offset += info.Size as usize;
            }
        } else {
            eprintln!("Failed to get CPU information");
        }
    }

    cpus
}

fn main() -> color_eyre::Result<()> {
    let cpu_cores = scan_cpu_cores();

    let config = fs::read("./Raven.toml")
        .map(|inpts| toml::from_slice::<Config>(&inpts))
        .wrap_err("Failed to read Raven.toml")?
        .wrap_err("Failed to parse Raven.toml")?;

    loop {
        let processes = scan_processes(&cpu_cores)?;

        for process in processes {
            if let Some(target_cores) = config.targets.get(&process.name) {
                let mut mask: usize = 0;
                for cpu in &cpu_cores {
                    if target_cores.contains(&cpu.core_type) {
                        mask |= 1 << cpu.logical_processor_index;
                    }
                }

                println!(
                    "Setting affinity for process {} (PID: {}) to mask {:b}",
                    process.name, process.pid, mask
                );
                if let Err(err) =
                    set_process_affinity(process.pid, mask).wrap_err("fail to set thread affinity")
                {
                    eprintln!(
                        "Error setting affinity for {} (PID: {}): {}",
                        process.name, process.pid, err
                    );
                }
            }
        }
        std::thread::sleep(std::time::Duration::from_secs(1));
    }
}
