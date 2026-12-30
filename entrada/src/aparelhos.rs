//! Lê os aparelhos por interfaces públicas do Windows: XInput para os da
//! família Xbox e os emulados, Raw Input com o HID para o DualSense. Sem gancho
//! no sistema: o Raw Input só chega com a janela na frente.

use std::ffi::c_void;
use std::time::{Duration, Instant};
use std::sync::{Mutex, PoisonError};

use windows::Win32::Devices::HumanInterfaceDevice::*;
use windows::Win32::Foundation::{ERROR_BAD_ARGUMENTS, ERROR_DEVICE_NOT_CONNECTED, ERROR_SUCCESS, HANDLE, HWND, LPARAM, WPARAM};
use windows::Win32::UI::Input::XboxController::*;
use windows::Win32::UI::Input::*;
use windows::Win32::UI::WindowsAndMessaging::{GIDC_REMOVAL, GetForegroundWindow, GetWindowThreadProcessId, WM_INPUT, WM_INPUT_DEVICE_CHANGE};
use windows::core::{PWSTR, Result};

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

#[derive(Default)]
struct ColetorXInput {
    ligados: [bool; 4],
    procurar: Option<Instant>,
}

pub struct Aparelhos {
    xinput: ColetorXInput,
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
        Ok(Self { xinput: ColetorXInput::default(), rota: Rota::default(), comeco: Instant::now(), sonys: Vec::new(), proximo: 0 })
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
        let mut todos = self.xinput.ler();
        todos.extend(self.sonys.iter().map(|s| (Fonte::DualSense(s.numero), s.agora)));
        self.rota.escolher(&todos, self.comeco.elapsed().as_millis() as u64)
    }
}

impl ColetorXInput {
    /// A mesma coleta XInput usada na janela e no programa PC.
    fn ler(&mut self) -> Vec<(Fonte, Controle)> {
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
        todos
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

/// Escreve uma publicação filtrada conforme a estrutura pública do Windows.
#[allow(non_snake_case)]
unsafe fn escrever_estado(p: crate::Pacote, estado: *mut XINPUT_STATE) -> u32 {
    let [sThumbLX, sThumbLY, sThumbRX, sThumbRY] = p.eixos;
    let Gamepad = XINPUT_GAMEPAD {
        wButtons: windows::Win32::UI::Input::XboxController::XINPUT_GAMEPAD_BUTTON_FLAGS(p.botoes),
        bLeftTrigger: p.gatilhos[0],
        bRightTrigger: p.gatilhos[1],
        sThumbLX, sThumbLY, sThumbRX, sThumbRY,
    };
    // SAFETY: conforme o contrato da função chamadora.
    unsafe { estado.write(XINPUT_STATE { dwPacketNumber: p.numero, Gamepad }) };
    ERROR_SUCCESS.0
}

/// `XInputGetState` para a janela de prova: só o que o menu não segurou.
///
/// # Safety
/// `estado` é nulo ou aponta para um `XINPUT_STATE` que se pode escrever.
pub unsafe extern "system" fn xinput_get_state(qual: u32, estado: *mut XINPUT_STATE) -> u32 {
    if estado.is_null() || qual > 3 {
        return ERROR_BAD_ARGUMENTS.0;
    }
    let Some(p) = crate::xinput(qual) else { return ERROR_DEVICE_NOT_CONNECTED.0 };
    // SAFETY: o destino foi validado como não nulo, e o chamador garante seu tamanho.
    unsafe { escrever_estado(p, estado) }
}

/// Verifica a janela que de fato está na frente e pertence a este processo.
/// Nunca inscreve Raw Input na janela do programa, nem consulta outro processo.
fn janela_propria() -> Option<usize> {
    // SAFETY: consultas Win32, PID de saída nosso e janela observada pelo sistema.
    let janela = unsafe { GetForegroundWindow() };
    if janela.0.is_null() {
        return None;
    }
    let mut pid = 0;
    let thread = unsafe { GetWindowThreadProcessId(janela, Some(&mut pid)) };
    (thread != 0 && pid == std::process::id()).then_some(janela.0 as usize)
}

struct ProgramaHost {
    coletor: ColetorXInput,
    entrada: crate::jogo::ProgramaEntrada,
    comeco: Instant,
}

impl ProgramaHost {
    fn novo() -> Self {
        Self { coletor: ColetorXInput::default(), entrada: crate::jogo::ProgramaEntrada::default(), comeco: Instant::now() }
    }

    fn ler(&mut self) -> Option<crate::Pacote> {
        let agora = self.comeco.elapsed().as_millis() as u64;
        let coletor = &mut self.coletor;
        let p = self.entrada.amostrar(agora, janela_propria, |reiniciar| {
            if reiniciar {
                *coletor = ColetorXInput::default();
            }
            coletor.ler()
        });
        if let Some(v) = self.entrada.parar() {
            // SAFETY: estrutura nossa. Se o controle já saiu, não há o que parar.
            unsafe { XInputSetState(v, &XINPUT_VIBRATION::default()) };
        }
        p
    }
}

static PROGRAMA: Mutex<Option<ProgramaHost>> = Mutex::new(None);

/// Um único dono por execução do programa PC; nunca o snapshot da janela.
/// Ao sair normalmente, inclusive falha, o estado fica indisponível.
#[must_use]
pub struct SessaoPrograma(());

impl Drop for SessaoPrograma {
    fn drop(&mut self) {
        *PROGRAMA.lock().unwrap_or_else(PoisonError::into_inner) = None;
    }
}

pub fn iniciar_programa() -> std::result::Result<SessaoPrograma, &'static str> {
    let mut p = PROGRAMA.lock().unwrap_or_else(PoisonError::into_inner);
    if p.is_some() {
        return Err("entrada do programa já está em uso");
    }
    *p = Some(ProgramaHost::novo());
    Ok(SessaoPrograma(()))
}

/// Entrada de um programa PC com janela própria na frente. Sem painel: não
/// há captura nem remapeamento neste modo ainda. O jogo vê a publicação
/// filtrada do controle ativo (posição 0), nunca a resposta bruta do host.
///
/// # Safety
/// `estado` é nulo ou aponta para um `XINPUT_STATE` que se pode escrever.
pub unsafe extern "system" fn xinput_get_state_programa(qual: u32, estado: *mut XINPUT_STATE) -> u32 {
    if estado.is_null() || qual > 3 {
        return ERROR_BAD_ARGUMENTS.0;
    }
    if qual != 0 {
        return ERROR_DEVICE_NOT_CONNECTED.0;
    }
    let mut dono = PROGRAMA.lock().unwrap_or_else(PoisonError::into_inner);
    let Some(p) = dono.as_mut().and_then(ProgramaHost::ler) else { return ERROR_DEVICE_NOT_CONNECTED.0 };
    // SAFETY: o destino foi validado como não nulo, e o chamador garante seu tamanho.
    unsafe { escrever_estado(p, estado) }
}

/// As outras perguntas do XInput, para o mesmo controle que `xinput_get_state_programa` mostra na posição 0. Sem isto iriam
/// à posição 0 do Windows, que pode ser outro controle, e com a janela de outro programa na frente.
fn no_controle_do_programa(qual: u32, pedir: impl FnOnce(&mut crate::jogo::ProgramaEntrada, u32) -> u32) -> u32 {
    if qual > 3 {
        return ERROR_BAD_ARGUMENTS.0;
    }
    let mut dono = PROGRAMA.lock().unwrap_or_else(PoisonError::into_inner);
    let Some(p) = dono.as_mut().filter(|_| qual == 0) else { return ERROR_DEVICE_NOT_CONNECTED.0 };
    match p.ler().and_then(|_| p.entrada.posicao()) {
        Some(real) => pedir(&mut p.entrada, real),
        None => ERROR_DEVICE_NOT_CONNECTED.0,
    }
}

/// # Safety
/// Como a do Windows.
pub unsafe extern "system" fn xinput_set_state_programa(qual: u32, vibracao: *const XINPUT_VIBRATION) -> u32 {
    if vibracao.is_null() {
        return ERROR_BAD_ARGUMENTS.0;
    }
    // SAFETY: o ponteiro de quem chamou, que não é nulo.
    no_controle_do_programa(qual, |entrada, real| {
        entrada.vibrou();
        unsafe { XInputSetState(real, vibracao) }
    })
}

/// # Safety
/// Como a do Windows.
pub unsafe extern "system" fn xinput_get_capabilities_programa(qual: u32, quais: XINPUT_FLAG, saida: *mut XINPUT_CAPABILITIES) -> u32 {
    if saida.is_null() {
        return ERROR_BAD_ARGUMENTS.0;
    }
    // SAFETY: o ponteiro de quem chamou, que não é nulo.
    no_controle_do_programa(qual, |_, real| unsafe { XInputGetCapabilities(real, quais, saida) })
}

/// # Safety
/// Como a do Windows.
pub unsafe extern "system" fn xinput_get_battery_programa(qual: u32, tipo: BATTERY_DEVTYPE, saida: *mut XINPUT_BATTERY_INFORMATION) -> u32 {
    if saida.is_null() {
        return ERROR_BAD_ARGUMENTS.0;
    }
    // SAFETY: o ponteiro de quem chamou, que não é nulo.
    no_controle_do_programa(qual, |_, real| unsafe { XInputGetBatteryInformation(real, tipo, saida) })
}

/// # Safety
/// Como a do Windows.
pub unsafe extern "system" fn xinput_get_keystroke_programa(qual: u32, reservado: u32, tecla: *mut XINPUT_KEYSTROKE) -> u32 {
    if tecla.is_null() {
        return ERROR_BAD_ARGUMENTS.0;
    }
    let qual = if qual == XUSER_INDEX_ANY { 0 } else { qual };
    // SAFETY: o ponteiro de quem chamou, que não é nulo; o Windows o preenche antes de se mudar a posição.
    no_controle_do_programa(qual, |_, real| unsafe {
        let r = XInputGetKeystroke(real, Some(reservado), tecla);
        if r == ERROR_SUCCESS.0 {
            (*tecla).UserIndex = 0;
        }
        r
    })
}

/// # Safety
/// Como a do Windows.
pub unsafe extern "system" fn xinput_get_audio_programa(qual: u32, saida: PWSTR, n_saida: *mut u32, captura: PWSTR, n_captura: *mut u32) -> u32 {
    // SAFETY: os ponteiros de quem chamou, que podem ser nulos.
    no_controle_do_programa(qual, |_, real| unsafe { XInputGetAudioDeviceIds(real, Some(saida), Some(n_saida), Some(captura), Some(n_captura)) })
}

/// O que `fruki programa` põe no lugar das funções do XInput; `None` para as que não dependem da posição.
pub fn xinput_programa(dll: &str, nome: Option<&str>, ordinal: u16) -> Option<*const c_void> {
    let nome = match (dll, nome) {
        ("xinput1_4.dll" | "xinput1_3.dll" | "xinput9_1_0.dll" | "xinputuap.dll", Some(n)) => n,
        // A biblioteca do SDK pede a 1_4 só por número. O 10 não há na 1_3.
        ("xinput1_4.dll" | "xinput1_3.dll", None) => match ordinal {
            2 => "XInputGetState",
            3 => "XInputSetState",
            4 => "XInputGetCapabilities",
            7 => "XInputGetBatteryInformation",
            8 => "XInputGetKeystroke",
            10 if dll == "xinput1_4.dll" => "XInputGetAudioDeviceIds",
            _ => return None,
        },
        _ => return None,
    };
    Some(match nome {
        "XInputGetState" => xinput_get_state_programa as *const c_void,
        "XInputSetState" => xinput_set_state_programa as *const c_void,
        "XInputGetCapabilities" => xinput_get_capabilities_programa as *const c_void,
        "XInputGetBatteryInformation" => xinput_get_battery_programa as *const c_void,
        "XInputGetKeystroke" => xinput_get_keystroke_programa as *const c_void,
        "XInputGetAudioDeviceIds" => xinput_get_audio_programa as *const c_void,
        _ => return None,
    })
}

#[cfg(test)]
mod programa_provas {
    use super::*;

    #[test]
    fn as_quatro_dlls_e_so_o_que_depende_da_posicao() {
        let get = Some(xinput_get_state_programa as *const c_void);
        for dll in ["xinput1_4.dll", "xinput1_3.dll", "xinput9_1_0.dll", "xinputuap.dll"] {
            assert_eq!(xinput_programa(dll, Some("XInputGetState"), 0), get);
            assert_eq!(xinput_programa(dll, Some("XInputEnable"), 0), None);
        }
        assert_eq!(xinput_programa("xinput1_3.dll", None, 2), get);
        assert_eq!(xinput_programa("xinput9_1_0.dll", None, 2), None);
        for (n, nome) in [(3, "XInputSetState"), (4, "XInputGetCapabilities"), (7, "XInputGetBatteryInformation"), (8, "XInputGetKeystroke"), (10, "XInputGetAudioDeviceIds")] {
            let f = xinput_programa("xinput1_4.dll", None, n);
            assert!(f.is_some() && f == xinput_programa("xinput1_4.dll", Some(nome), 0), "{n}");
        }
        assert_eq!(xinput_programa("user32.dll", Some("XInputGetState"), 0), None);
        let v = XINPUT_VIBRATION::default();
        // Sem programa, ou noutra posição, não se chega ao controle de ninguém.
        assert_eq!(unsafe { xinput_set_state_programa(1, &v) }, ERROR_DEVICE_NOT_CONNECTED.0);
        assert_eq!(unsafe { xinput_set_state_programa(4, &v) }, ERROR_BAD_ARGUMENTS.0);
        assert_eq!(unsafe { xinput_set_state_programa(0, std::ptr::null()) }, ERROR_BAD_ARGUMENTS.0);
    }

    #[test]
    fn sessao_pode_ter_um_unico_dono_e_limpa_ao_sair() {
        let mut estado = XINPUT_STATE::default();
        // Sem sessão, uma consulta válida não tenta ler controle/foreground.
        assert_eq!(unsafe { xinput_get_state_programa(0, &mut estado) }, ERROR_DEVICE_NOT_CONNECTED.0);
        {
            let _dono = iniciar_programa().unwrap();
            assert!(iniciar_programa().is_err());
            assert_eq!(unsafe { xinput_get_state_programa(4, &mut estado) }, ERROR_BAD_ARGUMENTS.0);
            assert_eq!(unsafe { xinput_get_state_programa(0, std::ptr::null_mut()) }, ERROR_BAD_ARGUMENTS.0);
            assert_eq!(unsafe { xinput_get_state_programa(1, &mut estado) }, ERROR_DEVICE_NOT_CONNECTED.0);
        }
        assert_eq!(unsafe { xinput_get_state_programa(0, &mut estado) }, ERROR_DEVICE_NOT_CONNECTED.0);
        assert!(iniciar_programa().is_ok());
    }
}
