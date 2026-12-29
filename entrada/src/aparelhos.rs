//! Lê os aparelhos por interfaces públicas do Windows: XInput para os da
//! família Xbox e os emulados, Raw Input com o HID para o DualSense. Sem gancho
//! no sistema: o Raw Input só chega com a janela na frente.

use std::ffi::c_void;
use std::time::{Duration, Instant};

use windows::Win32::Devices::HumanInterfaceDevice::*;
use windows::Win32::Foundation::{ERROR_BAD_ARGUMENTS, ERROR_DEVICE_NOT_CONNECTED, ERROR_SUCCESS, HANDLE, HWND, LPARAM, WPARAM};
use windows::Win32::UI::Input::XboxController::{XINPUT_GAMEPAD, XINPUT_STATE, XInputGetState};
use windows::Win32::UI::Input::*;
use windows::Win32::UI::WindowsAndMessaging::{GIDC_REMOVAL, WM_INPUT, WM_INPUT_DEVICE_CHANGE};
use windows::core::Result;

use fruki_core::fruki_menu::FrukiButton as B;

use crate::{Controle, Fonte, Rota, dualsense};

const SONY: u32 = 0x054c;
/// DualSense e DualSense Edge.
const MODELOS: [u32; 2] = [0x0ce6, 0x0df2];
const PAGINA_GERAL: u16 = 0x01;
const PAGINA_BOTOES: u16 = 0x09;
const USO_GAMEPAD: u16 = 0x05;
/// Perguntar por uma posição vazia do XInput é caro, e a documentação pede para
/// não fazer isso a cada quadro.
const PROCURAR_A_CADA: Duration = Duration::from_secs(2);

struct Sony {
    numero: u32,
    aparelho: HANDLE,
    /// O descritor, como o Windows o entrega; `u64` pelo alinhamento.
    descritor: Vec<u64>,
    agora: Controle,
}

pub struct Aparelhos {
    ligados: [bool; 4],
    procurar: Option<Instant>,
    rota: Rota,
    comeco: Instant,
    sonys: Vec<Sony>,
    proximo: u32,
}

fn do_xinput(g: &XINPUT_GAMEPAD) -> Controle {
    const BITS: [(u16, B); 14] = [
        (0x0001, B::DpadUp), (0x0002, B::DpadDown), (0x0004, B::DpadLeft), (0x0008, B::DpadRight), (0x0010, B::Menu), (0x0020, B::View),
        (0x0040, B::LeftStick), (0x0080, B::RightStick), (0x0100, B::Lb), (0x0200, B::Rb), (0x1000, B::South), (0x2000, B::East),
        (0x4000, B::West), (0x8000, B::North),
    ];
    Controle {
        botoes: BITS.iter().filter(|(x, _)| g.wButtons.0 & x != 0).fold(0, |m, (_, b)| m | b.mask()),
        gatilhos: [g.bLeftTrigger, g.bRightTrigger],
        eixos: [g.sThumbLX, g.sThumbLY, g.sThumbRX, g.sThumbRY],
    }
}

impl Aparelhos {
    /// Pede ao Windows os relatórios HID de controles para esta janela.
    pub fn novo(janela: HWND) -> Result<Self> {
        let pedido = RAWINPUTDEVICE { usUsagePage: PAGINA_GERAL, usUsage: USO_GAMEPAD, dwFlags: RIDEV_DEVNOTIFY, hwndTarget: janela };
        // SAFETY: pedido nosso, para uma janela nossa.
        unsafe { RegisterRawInputDevices(&[pedido], size_of::<RAWINPUTDEVICE>() as u32) }?;
        Ok(Self { ligados: [false; 4], procurar: None, rota: Rota::default(), comeco: Instant::now(), sonys: Vec::new(), proximo: 0 })
    }

    /// Repassa as mensagens da janela. As que não são de controle são ignoradas.
    pub fn mensagem(&mut self, m: u32, w: WPARAM, l: LPARAM) {
        match m {
            WM_INPUT => self.relatorio(HRAWINPUT(l.0 as *mut c_void)),
            WM_INPUT_DEVICE_CHANGE if w.0 == GIDC_REMOVAL as usize => {
                let foi = HANDLE(l.0 as *mut c_void);
                self.sonys.retain(|s| s.aparelho != foi);
            }
            _ => {}
        }
    }

    fn relatorio(&mut self, r: HRAWINPUT) {
        const CABECA: u32 = size_of::<RAWINPUTHEADER>() as u32;
        let mut n = 0;
        // SAFETY: com destino nulo só responde o tamanho.
        unsafe { GetRawInputData(r, RID_INPUT, None, &mut n, CABECA) };
        // Um relatório de controle tem dezenas de bytes.
        if !(size_of::<RAWINPUT>()..4096).contains(&(n as usize)) {
            return;
        }
        let mut dados = vec![0u64; (n as usize).div_ceil(8)];
        // SAFETY: `dados` tem pelo menos `n` bytes, alinhados para RAWINPUT.
        let lidos = unsafe { GetRawInputData(r, RID_INPUT, Some(dados.as_mut_ptr().cast()), &mut n, CABECA) };
        // SAFETY: preenchido acima, com o tamanho conferido.
        let cru = unsafe { &*dados.as_ptr().cast::<RAWINPUT>() };
        if lidos != n || cru.header.dwType != RIM_TYPEHID.0 {
            return;
        }
        let aparelho = cru.header.hDevice;
        let qual = match self.sonys.iter().position(|s| s.aparelho == aparelho) {
            Some(i) => i,
            None => {
                let Some(descritor) = descritor_sony(aparelho) else { return };
                self.sonys.push(Sony { numero: self.proximo, aparelho, descritor, agora: Controle::default() });
                self.proximo += 1;
                self.sonys.len() - 1
            }
        };
        let s = &mut self.sonys[qual];
        // SAFETY: `dwType` diz que é HID.
        let hid = unsafe { &cru.data.hid };
        let (cada, quantos) = (hid.dwSizeHid as usize, hid.dwCount as usize);
        let comeco = std::mem::offset_of!(RAWINPUT, data) + std::mem::offset_of!(RAWHID, bRawData);
        // SAFETY: os mesmos `n` bytes, vistos como bytes.
        let bytes = unsafe { std::slice::from_raw_parts(dados.as_ptr().cast::<u8>(), n as usize) };
        // O mais novo é o último; tamanhos que não cabem são recusados aqui.
        let ultimo = quantos.checked_sub(1).and_then(|i| {
            let a = comeco.checked_add(cada.checked_mul(i)?)?;
            bytes.get(a..a.checked_add(cada)?)
        });
        if let Some(c) = ultimo.and_then(|rel| ler_sony(&s.descritor, rel)) {
            s.agora = c;
        }
    }

    /// Como está o controle agora, e por onde.
    pub fn ler(&mut self) -> Option<(Fonte, Controle)> {
        let procurar = self.procurar.is_none_or(|p| p.elapsed() >= PROCURAR_A_CADA);
        if procurar {
            self.procurar = Some(Instant::now());
        }
        let mut todos = Vec::new();
        for i in 0..4 {
            if !self.ligados[i] && !procurar {
                continue;
            }
            let mut e = XINPUT_STATE::default();
            // SAFETY: consulta que preenche a nossa estrutura.
            self.ligados[i] = unsafe { XInputGetState(i as u32, &mut e) } == ERROR_SUCCESS.0;
            if self.ligados[i] {
                todos.push((Fonte::XInput(i as u32), do_xinput(&e.Gamepad)));
            }
        }
        todos.extend(self.sonys.iter().map(|s| (Fonte::DualSense(s.numero), s.agora)));
        self.rota.escolher(&todos, self.comeco.elapsed().as_millis() as u64)
    }
}

/// O descritor do aparelho, se for um DualSense.
fn descritor_sony(a: HANDLE) -> Option<Vec<u64>> {
    let mut i = RID_DEVICE_INFO { cbSize: size_of::<RID_DEVICE_INFO>() as u32, ..Default::default() };
    let mut n = i.cbSize;
    // SAFETY: consulta com o tamanho da nossa estrutura.
    let r = unsafe { GetRawInputDeviceInfoW(Some(a), RIDI_DEVICEINFO, Some((&raw mut i).cast()), &mut n) };
    if r == 0 || r == u32::MAX || i.dwType != RIM_TYPEHID {
        return None;
    }
    // SAFETY: `dwType` diz que é HID.
    let hid = unsafe { i.Anonymous.hid };
    if hid.dwVendorId != SONY || !MODELOS.contains(&hid.dwProductId) {
        return None;
    }
    let mut n = 0;
    // SAFETY: com destino nulo só responde o tamanho.
    unsafe { GetRawInputDeviceInfoW(Some(a), RIDI_PREPARSEDDATA, None, &mut n) };
    if n == 0 || n > 1 << 20 {
        return None;
    }
    let mut d = vec![0u64; (n as usize).div_ceil(8)];
    // SAFETY: `d` tem pelo menos `n` bytes.
    let r = unsafe { GetRawInputDeviceInfoW(Some(a), RIDI_PREPARSEDDATA, Some(d.as_mut_ptr().cast()), &mut n) };
    (r != 0 && r != u32::MAX).then_some(d)
}

/// Um relatório, pelo que o descritor do próprio aparelho diz dele. `None`
/// quando não é o relatório dos botões.
fn ler_sony(descritor: &[u64], rel: &[u8]) -> Option<Controle> {
    let d = PHIDP_PREPARSED_DATA(descritor.as_ptr() as isize);
    let valor = |uso: u16| {
        let mut v = 0;
        // SAFETY: descritor inteiro, relatório com o tamanho junto.
        unsafe { HidP_GetUsageValue(HidP_Input, PAGINA_GERAL, None, uso, &mut v, d, rel) }.is_ok().then_some(v)
    };
    let byte = |uso| valor(uso).map(|v| v.min(255) as u8);
    let mut usos = [0u16; 32];
    let mut quantos = usos.len() as u32;
    // SAFETY: idem; escreve no máximo `quantos`.
    unsafe { HidP_GetUsages(HidP_Input, PAGINA_BOTOES, None, usos.as_mut_ptr(), &mut quantos, d, &mut rel.to_vec()) }.ok().ok()?;
    // X, Y, Z, Rz; o 8 da cruz é "solta".
    let eixos = [byte(0x30)?, byte(0x31)?, byte(0x32)?, byte(0x35)?];
    Some(dualsense(&usos[..quantos as usize], valor(0x39).unwrap_or(8), eixos, [byte(0x33)?, byte(0x34)?]))
}

/// `XInputGetState` para o programa: só o que o menu não segurou.
///
/// # Safety
/// `estado` é nulo ou aponta para um `XINPUT_STATE` que se pode escrever.
#[allow(non_snake_case)] // os nomes dos campos do XInput
pub unsafe extern "system" fn xinput_get_state(qual: u32, estado: *mut XINPUT_STATE) -> u32 {
    if estado.is_null() || qual > 3 {
        return ERROR_BAD_ARGUMENTS.0;
    }
    let Some(p) = crate::xinput(qual) else { return ERROR_DEVICE_NOT_CONNECTED.0 };
    let [sThumbLX, sThumbLY, sThumbRX, sThumbRY] = p.eixos;
    let Gamepad = XINPUT_GAMEPAD {
        wButtons: windows::Win32::UI::Input::XboxController::XINPUT_GAMEPAD_BUTTON_FLAGS(p.botoes),
        bLeftTrigger: p.gatilhos[0],
        bRightTrigger: p.gatilhos[1],
        sThumbLX, sThumbLY, sThumbRX, sThumbRY,
    };
    // SAFETY: conforme o contrato da função.
    unsafe { estado.write(XINPUT_STATE { dwPacketNumber: p.numero, Gamepad }) };
    ERROR_SUCCESS.0
}
