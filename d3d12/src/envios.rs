use std::collections::{HashMap, VecDeque};
use std::sync::Arc;

use fruki_contrato::{Anel, FrukiClass, Politica};
use fruki_core::fruki_stream::{FrukiQueueError, FrukiStreamScheduler, FrukiUpload};
use windows::Win32::Foundation::{E_INVALIDARG, E_OUTOFMEMORY};
use windows::Win32::Graphics::Direct3D12::*;
use windows::core::{Interface, Result};

use crate::apresenta::{buffer, na_textura, no_buffer};
use crate::comum::{Marco, Nucleo};
use crate::dispositivo::nosso;
use crate::recurso::proprio;

/// O alinhamento que o D3D12 pede para uma textura dentro de um buffer.
const ALINHAR: u64 = D3D12_TEXTURE_DATA_PLACEMENT_ALIGNMENT as u64;
/// Quantos lotes de cópia podem estar na placa ao mesmo tempo.
const ADIANTE: usize = 3;
const POR_LOTE: usize = 256;

#[derive(Debug)]
pub enum ErroEnvio {
    /// Só recursos que a placa apenas lê, sem amostragem múltipla e de um plano.
    Descricao,
    /// Os dados não têm o tamanho que a descrição pede.
    Tamanho { veio: u64, pede: u64 },
    Fila(FrukiQueueError),
}

/// Um recurso pronto: a cópia terminou na placa, e ele está em `COMMON`.
pub struct Entrega {
    pub chave: u64,
    /// O erro é do D3D12 ao criar, e definitivo. Falta de memória não chega
    /// aqui: o pedido fica na fila.
    pub recurso: Result<ID3D12Resource>,
}

#[derive(Default)]
pub struct Passo {
    pub entregas: Vec<Entrega>,
    /// Bytes de cópia enviados agora.
    pub enviados: u64,
    /// Pedidos que voltaram para a fila por falta de lugar.
    pub adiados: usize,
}

/// Um pedaço de textura no buffer: onde fica, quantas linhas e de que tamanho.
struct Parte {
    onde: D3D12_PLACED_SUBRESOURCE_FOOTPRINT,
    linhas: u32,
    linha: u64,
}

struct Trabalho {
    desc: D3D12_RESOURCE_DESC,
    /// Vazio para um buffer, que é um pedaço só.
    partes: Vec<Parte>,
    dados: Vec<u8>,
}

struct Lote {
    valor: u64,
    alocador: ID3D12CommandAllocator,
    itens: Vec<(u64, ID3D12Resource)>,
}

/// Cria recursos e enche-os pela fila de cópia, na ordem do
/// `FrukiStreamScheduler`, sem passar de um tanto por vez.
///
/// Um pedido só termina quando a placa acaba a cópia e `quadro` o entrega: até
/// lá a chave não pode repetir, e ninguém recebe um recurso pela metade.
///
/// shortcut: os dados ficam em memória até a cópia sair; ler direto do arquivo
/// para o buffer quando houver de onde ler.
pub struct Envios {
    nucleo: Arc<Nucleo>,
    disp: ID3D12Device,
    marco: Marco,
    lista: ID3D12GraphicsCommandList,
    subida: ID3D12Resource,
    mapa: *mut u8,
    anel: Anel,
    por_vez: u64,
    agenda: FrukiStreamScheduler,
    trabalhos: HashMap<u64, Trabalho>,
    livres: Vec<ID3D12CommandAllocator>,
    na_placa: VecDeque<Lote>,
    /// Terminadas e ainda não levadas: um erro no meio do quadro não as perde.
    prontas: Vec<Entrega>,
}

// SAFETY: `mapa` é memória da `subida`, que é nossa e vai junto; os objetos do
// D3D12 aceitam qualquer thread, e `&mut` garante uma por vez.
unsafe impl Send for Envios {}

impl Envios {
    /// `disp` tem de ser um dispositivo da Fruki. `por_vez` é o máximo de bytes
    /// de uma chamada de [`quadro`](Self::quadro), e do maior pedido; `buffer_bytes`,
    /// o que pode estar a caminho ao todo.
    pub fn novo(disp: &ID3D12Device, buffer_bytes: u64, por_vez: u64, max_pedidos: usize) -> Result<Self> {
        let buffer_bytes = buffer_bytes.next_multiple_of(ALINHAR);
        if por_vez == 0 || por_vez > buffer_bytes {
            return Err(E_INVALIDARG.into());
        }
        let nosso = nosso(disp).ok_or(E_INVALIDARG)?;
        // SAFETY: descrições nossas, num dispositivo vivo.
        unsafe {
            let d = D3D12_COMMAND_QUEUE_DESC { Type: D3D12_COMMAND_LIST_TYPE_COPY, ..Default::default() };
            let mut livres = Vec::new();
            for _ in 0..ADIANTE {
                livres.push(disp.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_COPY)?);
            }
            let lista: ID3D12GraphicsCommandList = disp.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_COPY, &livres[0], None)?;
            lista.Close()?;
            let subida = buffer(disp, D3D12_HEAP_TYPE_UPLOAD, buffer_bytes)?;
            let mut mapa = std::ptr::null_mut();
            subida.Map(0, Some(&D3D12_RANGE { Begin: 0, End: 0 }), Some(&mut mapa))?;
            Ok(Self {
                nucleo: nosso.nucleo.clone(),
                disp: disp.clone(),
                marco: Marco::novo(disp, disp.CreateCommandQueue(&d)?)?,
                lista,
                subida,
                mapa: mapa.cast(),
                anel: Anel::novo(buffer_bytes),
                por_vez,
                agenda: FrukiStreamScheduler::new(max_pedidos, por_vez),
                trabalhos: HashMap::new(),
                livres,
                na_placa: VecDeque::new(),
                prontas: Vec::new(),
            })
        }
    }

    /// A fila de cópia, para quem precisa sincronizar com ela.
    pub fn fila(&self) -> &ID3D12CommandQueue {
        &self.marco.fila
    }

    /// Quantos pedidos ainda não foram entregues.
    pub fn pendentes(&self) -> usize {
        self.agenda.pending()
    }

    /// Põe na fila. `dados` traz todas as partes na ordem do D3D12, linhas sem
    /// folga. Recusado, eles voltam com o motivo: com a fila cheia é só pedir
    /// de novo mais tarde.
    pub fn pedir(&mut self, chave: u64, classe: FrukiClass, desc: D3D12_RESOURCE_DESC, dados: Vec<u8>) -> std::result::Result<(), (ErroEnvio, Vec<u8>)> {
        let Some((partes, pede, bytes)) = self.medir(&desc) else { return Err((ErroEnvio::Descricao, dados)) };
        if dados.len() as u64 != pede {
            return Err((ErroEnvio::Tamanho { veio: dados.len() as u64, pede }, dados));
        }
        if let Err(e) = self.agenda.enqueue(FrukiUpload { key: chave, bytes, class: classe }) {
            return Err((ErroEnvio::Fila(e), dados));
        }
        self.trabalhos.insert(chave, Trabalho { desc, partes, dados });
        Ok(())
    }

    /// As partes, os bytes que o programa tem de dar e os que ocupam no buffer.
    fn medir(&self, d: &D3D12_RESOURCE_DESC) -> Option<(Vec<Parte>, u64, u64)> {
        if d.Flags.0 & !D3D12_RESOURCE_FLAG_DENY_SHADER_RESOURCE.0 != 0 || d.SampleDesc.Count != 1 {
            return None;
        }
        if d.Dimension == D3D12_RESOURCE_DIMENSION_BUFFER {
            return Some((Vec::new(), d.Width, d.Width.checked_next_multiple_of(ALINHAR)?));
        }
        let mut f = D3D12_FEATURE_DATA_FORMAT_INFO { Format: d.Format, PlaneCount: 0 };
        let fatias = if d.Dimension == D3D12_RESOURCE_DIMENSION_TEXTURE3D { 1 } else { u32::from(d.DepthOrArraySize) };
        let n = u32::from(d.MipLevels) * fatias;
        // Zero níveis pediria a corrente toda, que quem chama não descreveu.
        if n == 0 || n > D3D12_REQ_SUBRESOURCES {
            return None;
        }
        let (mut onde, mut linhas, mut linha) = (vec![Default::default(); n as usize], vec![0u32; n as usize], vec![0u64; n as usize]);
        let mut total = 0;
        // SAFETY: consultas em estruturas e listas nossas, de `n` lugares.
        unsafe {
            self.disp.CheckFeatureSupport(D3D12_FEATURE_FORMAT_INFO, (&raw mut f).cast(), size_of_val(&f) as u32).ok()?;
            let (o, l, t) = (Some(onde.as_mut_ptr()), Some(linhas.as_mut_ptr()), Some(linha.as_mut_ptr()));
            self.disp.GetCopyableFootprints(d, 0, n, 0, o, l, t, Some(&mut total));
        }
        if f.PlaneCount != 1 || total == u64::MAX {
            return None;
        }
        let partes: Vec<_> = onde.into_iter().zip(linhas).zip(linha).map(|((onde, linhas), linha)| Parte { onde, linhas, linha }).collect();
        let pede = partes.iter().map(|p| p.linha * u64::from(p.linhas) * u64::from(p.onde.Footprint.Depth)).sum();
        Some((partes, pede, total.checked_next_multiple_of(ALINHAR)?))
    }

    /// Entrega o que terminou e envia o próximo lote. Um erro é do dispositivo,
    /// não de um pedido: nada se perde, e pode-se chamar de novo.
    pub fn quadro(&mut self) -> Result<Passo> {
        self.recolher()?;
        let passo = self.enviar()?;
        let entregas = std::mem::take(&mut self.prontas);
        // Só aqui a chave e a vaga voltam: até sair, a entrega ainda é um pedido.
        for x in &entregas {
            let certo = self.agenda.complete(x.chave);
            debug_assert!(certo.is_ok(), "{certo:?}");
        }
        Ok(Passo { entregas, ..passo })
    }

    fn enviar(&mut self) -> Result<Passo> {
        let mut passo = Passo::default();
        self.marco.sinalizar()?;
        if self.agenda.pending() == self.agenda.in_flight() {
            return Ok(passo);
        }
        let lista: ID3D12CommandList = self.lista.cast()?;
        let Some(alocador) = self.livres.pop() else { return Ok(passo) };
        // SAFETY: a placa já terminou com este alocador, e a lista está fechada.
        if let Err(e) = unsafe { alocador.Reset().and_then(|()| self.lista.Reset(&alocador, None)) } {
            self.livres.push(alocador);
            return Err(e);
        }

        let pc = self.nucleo.politica.pc(&|| self.nucleo.conta());
        let lote = self.agenda.schedule(self.por_vez.min(self.anel.maior()), POR_LOTE, pc);
        let (mut itens, mut adiados) = (Vec::new(), Vec::new());
        for u in lote {
            match self.gravar(&u) {
                Ok(Some(r)) => {
                    passo.enviados += u.bytes;
                    itens.push((u.key, r));
                }
                Ok(None) => adiados.push(u.key),
                Err(e) if e.code() == E_OUTOFMEMORY => adiados.push(u.key),
                Err(e) => {
                    self.terminou(u.key);
                    self.prontas.push(Entrega { chave: u.key, recurso: Err(e) });
                }
            }
        }
        passo.adiados = adiados.len();
        // SAFETY: a lista que acabou de ser aberta.
        let fechou = unsafe { self.lista.Close() };
        if fechou.is_err() {
            adiados.extend(itens.drain(..).map(|(c, _)| c));
        }
        // De trás para a frente: cada um volta para o começo da fila dele.
        for &c in adiados.iter().rev() {
            let certo = self.agenda.retry(c);
            debug_assert!(certo.is_ok(), "{certo:?}");
        }
        if itens.is_empty() {
            self.anel.fechar(self.marco.enviado);
            self.livres.push(alocador);
            return fechou.map(|()| passo);
        }
        let valor = self.marco.enviado + 1;
        self.anel.fechar(valor);
        for (c, _) in &itens {
            self.trabalhos.remove(c);
        }
        // Tudo o que a lista usa fica guardado no lote, mesmo se o sinal falhar.
        self.na_placa.push_back(Lote { valor, alocador, itens });
        self.marco.enviar(lista)?;
        Ok(passo)
    }

    fn terminou(&mut self, chave: u64) {
        self.trabalhos.remove(&chave);
    }

    fn recolher(&mut self) -> Result<()> {
        let ate = self.marco.ate()?;
        self.anel.chegou(ate);
        while self.na_placa.front().is_some_and(|l| l.valor <= ate) {
            let l = self.na_placa.pop_front().expect("visto acima");
            self.livres.push(l.alocador);
            for (chave, r) in l.itens {
                self.terminou(chave);
                self.prontas.push(Entrega { chave, recurso: Ok(r) });
            }
        }
        Ok(())
    }

    /// Cria o recurso, põe os dados no buffer e grava a cópia. `None`: agora não.
    fn gravar(&mut self, u: &FrukiUpload) -> Result<Option<ID3D12Resource>> {
        let t = &self.trabalhos[&u.key];
        let p = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() };
        let (nada, comum) = (D3D12_HEAP_FLAG_NONE, D3D12_RESOURCE_STATE_COMMON);
        let r = proprio(&self.nucleo, self.disp.clone(), &p, nada, &t.desc, (u.class, u.class != FrukiClass::Essential), |p, g, s| {
            no_hosp!(self.nucleo.hosp, CreateCommittedResource, p, nada, &t.desc, comum, std::ptr::null(), g, s)
        })?;
        let Some(r) = r else { return Ok(None) };
        let Some(em) = self.anel.pegar(u.bytes) else { return Ok(None) };
        // De COMMON o D3D12 promove sozinho a COPY_DEST, e na fila de cópia o
        // recurso volta sozinho a COMMON no fim da lista: não há barreiras.
        // SAFETY: o pedaço é só nosso até a cerca passar, e `medir` conferiu que
        // os dados têm exatamente o tamanho das partes.
        unsafe {
            if t.partes.is_empty() {
                std::ptr::copy_nonoverlapping(t.dados.as_ptr(), self.mapa.add(em as usize), t.dados.len());
                self.lista.CopyBufferRegion(&r, 0, &self.subida, em, t.dados.len() as u64);
                return Ok(Some(r));
            }
            let mut resto = &t.dados[..];
            for (i, p) in t.partes.iter().enumerate() {
                let mut onde = p.onde;
                onde.Offset += em;
                let mut para = onde.Offset;
                for _ in 0..u64::from(p.linhas) * u64::from(onde.Footprint.Depth) {
                    let (linha, depois) = resto.split_at(p.linha as usize);
                    std::ptr::copy_nonoverlapping(linha.as_ptr(), self.mapa.add(para as usize), linha.len());
                    para += u64::from(onde.Footprint.RowPitch);
                    resto = depois;
                }
                self.lista.CopyTextureRegion(&na_textura(&r, i as u32), 0, 0, 0, &no_buffer(&self.subida, onde), None);
            }
        }
        Ok(Some(r))
    }
}

impl Drop for Envios {
    fn drop(&mut self) {
        // A placa ainda pode estar lendo o buffer.
        self.marco.soltar((std::mem::take(&mut self.na_placa), self.lista.clone(), self.subida.clone()));
    }
}

/// Um driver que falha só no papel: os métodos do sistema são trocados na
/// tabela, e a cópia de verdade sempre anda. Rodam no Windows.
#[cfg(test)]
pub(crate) mod provas {
    use std::ffi::c_void;
    use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering::SeqCst};
    use std::sync::{Mutex, mpsc};
    use std::time::{Duration, Instant};

    use fruki_contrato::{Conta, Epocas, Onde, Pedido};
    use windows::Win32::Foundation::E_FAIL;
    use windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_11_0;
    use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_UNKNOWN, DXGI_SAMPLE_DESC};
    use windows::Win32::Graphics::Dxgi::DXGI_ERROR_DEVICE_HUNG;
    use windows::core::{AsImpl, HRESULT};

    use super::*;
    use crate::fila::Fila;
    use crate::recurso::Cerca;
    use crate::{envolver, executar, retidas, vivos};

    /// Quantos sinais da cerca dos envios ainda vão falhar.
    pub static FALHAM: AtomicU32 = AtomicU32::new(0);
    /// A cerca dos envios no sistema; os outros sinais passam. Zero é qualquer uma.
    static CERCA: AtomicUsize = AtomicUsize::new(0);
    /// O que o dispositivo responde e o que a cerca diz: andam juntos no sistema,
    /// mas cada um pode mentir sozinho.
    static PERDIDO: AtomicBool = AtomicBool::new(false);
    static CERCA_NO_FIM: AtomicBool = AtomicBool::new(false);
    static TABELAS: Mutex<Option<(ID3D12CommandQueue_Vtbl, ID3D12Fence_Vtbl, ID3D12Device_Vtbl)>> = Mutex::new(None);
    static ORDEM: Mutex<Vec<&str>> = Mutex::new(Vec::new());
    /// O relógio da cópia, como a política o ouviu: enviado e concluído.
    static EPOCAS: Mutex<(u64, u64)> = Mutex::new((0, 0));

    fn certas<T>(f: impl Fn(&(ID3D12CommandQueue_Vtbl, ID3D12Fence_Vtbl, ID3D12Device_Vtbl)) -> T) -> T {
        f(TABELAS.lock().unwrap().as_ref().unwrap())
    }
    pub unsafe extern "system" fn sinal(q: *mut c_void, c: *mut c_void, v: u64) -> HRESULT {
        if [0, c as usize].contains(&CERCA.load(SeqCst)) && FALHAM.fetch_update(SeqCst, SeqCst, |n| n.checked_sub(1)).is_ok() {
            return E_FAIL;
        }
        let f = certas(|t| t.0.Signal);
        // SAFETY: os argumentos do sistema para o sistema.
        unsafe { f(q, c, v) }
    }
    unsafe extern "system" fn chegou(c: *mut c_void) -> u64 {
        if CERCA_NO_FIM.load(SeqCst) {
            return u64::MAX;
        }
        let f = certas(|t| t.1.GetCompletedValue);
        // SAFETY: idem.
        let v = unsafe { f(c) };
        if v > 0 {
            ORDEM.lock().unwrap().push("cerca");
        }
        v
    }
    unsafe extern "system" fn motivo(d: *mut c_void) -> HRESULT {
        if PERDIDO.load(SeqCst) {
            return DXGI_ERROR_DEVICE_HUNG;
        }
        let f = certas(|t| t.2.GetDeviceRemovedReason);
        // SAFETY: idem.
        unsafe { f(d) }
    }

    struct Anota;
    impl Politica for Anota {
        fn colocar(&self, _: &Pedido, _: &dyn Fn() -> Conta) -> Option<Onde> {
            Some(Onde::Placa)
        }
        fn liberado(&self, _: u64) {
            ORDEM.lock().unwrap().push("liberou");
        }
        fn enviado(&self, enviado: &Epocas, concluido: &Epocas) {
            *EPOCAS.lock().unwrap() = (enviado.copia, concluido.copia);
        }
    }

    /// Troca a tabela de um objeto do sistema e a devolve no fim.
    pub struct Troca<V: 'static>(*mut *const V, *const V, Box<V>);
    impl<V> Troca<V> {
        /// # Safety
        /// O objeto tem de viver mais que a troca.
        pub unsafe fn nova(o: *mut c_void, muda: impl FnOnce(&mut V)) -> Self {
            let lugar = o.cast::<*const V>();
            // SAFETY: a primeira palavra de um objeto COM é a tabela.
            unsafe {
                let certa = *lugar;
                let mut t = Box::new(certa.read());
                muda(&mut t);
                *lugar = &*t;
                Self(lugar, certa, t)
            }
        }
    }
    impl<V> Drop for Troca<V> {
        fn drop(&mut self) {
            // SAFETY: o objeto vive mais que a troca.
            unsafe { *self.0 = self.1 };
            let _ = &self.2;
        }
    }

    /// Lembra os métodos certos, e de que cerca do sistema os sinais vão falhar.
    pub fn espiar(fila: &ID3D12CommandQueue, cerca: &ID3D12Fence, nossa: &ID3D12Fence, hosp: &ID3D12Device) {
        CERCA.store(cerca.as_raw() as usize, SeqCst);
        // SAFETY: cópias de tabelas de ponteiros de função.
        *TABELAS.lock().unwrap() = Some(unsafe { (std::ptr::read(fila.vtable()), std::ptr::read(nossa.vtable()), std::ptr::read(hosp.vtable())) });
    }

    fn feitio(n: u64) -> D3D12_RESOURCE_DESC {
        let um = DXGI_SAMPLE_DESC { Count: 1, Quality: 0 };
        D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_BUFFER, Width: n, Height: 1, DepthOrArraySize: 1, MipLevels: 1, Format: DXGI_FORMAT_UNKNOWN,
            SampleDesc: um, Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR, ..Default::default()
        }
    }

    /// Roda `f` com um `Envios` num sistema espionado. Falha se passar de 10 s.
    fn com_espiao(f: impl FnOnce(Envios) + Send + 'static) {
        let _um = crate::UM_POR_VEZ.lock().unwrap_or_else(|e| e.into_inner());
        FALHAM.store(0, SeqCst);
        [&PERDIDO, &CERCA_NO_FIM].into_iter().for_each(|x| x.store(false, SeqCst));
        let (diz, ouve) = mpsc::channel();
        std::thread::spawn(move || {
            // SAFETY: os objetos do sistema vivem até as trocas serem desfeitas.
            unsafe {
                let mut hosp: Option<ID3D12Device> = None;
                D3D12CreateDevice(None, D3D_FEATURE_LEVEL_11_0, &mut hosp).unwrap();
                let hosp = hosp.unwrap();
                let disp = envolver(hosp.clone(), Box::new(Anota)).unwrap();
                let e = Envios::novo(&disp, 1 << 20, 1 << 18, 16).unwrap();
                let fila = <ID3D12CommandQueue as AsImpl<Fila>>::as_impl(&e.marco.fila).hosp.clone();
                let cerca = <ID3D12Fence as AsImpl<Cerca>>::as_impl(&e.marco.cerca).hosp.clone();
                // Na cerca a troca é no nosso objeto: há sistema que confere a
                // tabela dos dele.
                let nossa = e.marco.cerca.clone();
                espiar(&fila, &cerca, &nossa, &hosp);
                let q = Troca::<ID3D12CommandQueue_Vtbl>::nova(fila.as_raw(), |t| t.Signal = sinal);
                let c = Troca::<ID3D12Fence_Vtbl>::nova(nossa.as_raw(), |t| t.GetCompletedValue = chegou);
                // A tabela do dispositivo é a de uma versão mais nova: só um
                // método muda, no lugar, numa cópia do tamanho dela.
                let d1: ID3D12Device1 = hosp.cast().unwrap();
                let d = Troca::<ID3D12Device1_Vtbl>::nova(d1.as_raw(), |t| t.base__.GetDeviceRemovedReason = motivo);
                ORDEM.lock().unwrap().clear();
                f(e);
                drop((q, c, d));
            }
            let _ = diz.send(());
        });
        // `Disconnected` é uma verificação que falhou lá dentro.
        assert_eq!(ouve.recv_timeout(Duration::from_secs(10)), Ok(()), "`Timeout` é que travou esperando a cerca");
    }

    fn pedir(e: &mut Envios, chaves: std::ops::Range<u64>) {
        for c in chaves {
            assert!(e.pedir(c, FrukiClass::Visible, feitio(4096), vec![c as u8; 4096]).is_ok());
        }
    }

    /// Anda até nada pendente; as chaves entregues.
    fn acabar(e: &mut Envios) -> Vec<u64> {
        let mut v = Vec::new();
        for _ in 0..2000 {
            if let Ok(p) = e.quadro() {
                v.extend(p.entregas.into_iter().map(|x| (x.recurso.unwrap(), x.chave).1));
            }
            if e.pendentes() == 0 {
                break;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        v.sort_unstable();
        v
    }

    #[test]
    fn um_sinal_que_falha_nao_perde_entrega_nenhuma() {
        com_espiao(|mut e| {
            pedir(&mut e, 0..4);
            e.quadro().unwrap();
            // O primeiro lote acaba, e o quadro que o recolheria falha no envio.
            std::thread::sleep(Duration::from_millis(200));
            pedir(&mut e, 4..8);
            FALHAM.store(1, SeqCst);
            assert!(e.quadro().is_err(), "a falha tem de chegar a quem chama");
            assert_eq!(acabar(&mut e), (0..8).collect::<Vec<_>>());
        });
    }

    #[test]
    fn entrega_retida_por_um_erro_ainda_ocupa_a_chave_e_a_vaga() {
        com_espiao(|mut e| {
            pedir(&mut e, 0..4);
            e.quadro().unwrap();
            let enviado = e.marco.enviado;
            e.marco.esperar(enviado).unwrap();
            // Todas as vagas do visível: a última das 16 é do essencial.
            pedir(&mut e, 4..15);
            FALHAM.store(1, SeqCst);
            assert!(e.quadro().is_err());
            assert_eq!((e.prontas.len(), e.pendentes()), (4, 15));
            let dados = |c: u8| vec![c; 4096];
            let repetida = e.pedir(0, FrukiClass::Visible, feitio(4096), dados(0));
            assert!(matches!(repetida, Err((ErroEnvio::Fila(FrukiQueueError::Duplicate), d)) if d == dados(0)), "aceitou a chave de uma entrega não levada");
            let demais = e.pedir(15, FrukiClass::Visible, feitio(4096), dados(15));
            assert!(matches!(demais, Err((ErroEnvio::Fila(FrukiQueueError::Full), d)) if d == dados(15)), "a entrega não levada perdeu a vaga");
            assert_eq!(e.pendentes(), 15);
            assert_eq!(acabar(&mut e), (0..15).collect::<Vec<_>>());
            pedir(&mut e, 0..1);
            assert_eq!(acabar(&mut e), [0]);
        });
    }

    #[test]
    fn soltar_depois_de_um_sinal_que_falhou_espera_a_placa() {
        com_espiao(|mut e| {
            pedir(&mut e, 0..4);
            FALHAM.store(1, SeqCst);
            assert!(e.quadro().is_err());
            drop(e);
            let o = ORDEM.lock().unwrap().clone();
            let (primeira, liberou) = (o.first().copied(), o.iter().filter(|x| **x == "liberou").count());
            assert!(primeira == Some("cerca") && liberou >= 4, "{o:?}");
        });
    }

    #[test]
    fn sem_cerca_e_sem_perda_confirmada_nada_e_liberado() {
        // O sinal nunca vai; vai, e a placa não anda; ou a cerca diz o fim sem o
        // sistema confirmar perda nenhuma.
        for (vai, fim) in [(false, false), (true, false), (true, true)] {
            com_espiao(move |mut e| {
                pedir(&mut e, 0..4);
                FALHAM.store(if vai { 0 } else { u32::MAX }, SeqCst);
                let porta = e.disp.clone();
                // SAFETY: segura a placa, para a cerca não chegar sozinha.
                let porta: ID3D12Fence = unsafe { porta.CreateFence(0, D3D12_FENCE_FLAG_NONE) }.unwrap();
                unsafe { e.fila().Wait(&porta, 1) }.unwrap();
                assert_eq!(e.quadro().is_err(), !vai);
                CERCA_NO_FIM.store(fim, SeqCst);
                let (antes, retidas_antes) = (vivos(), retidas());
                drop(e);
                assert_eq!(retidas(), retidas_antes + 1, "prendeu sem contar");
                // Mesmo com a placa andando depois, o que ficou preso não volta.
                let o = ORDEM.lock().unwrap().clone();
                // SAFETY: a CPU abre a porta.
                unsafe { porta.Signal(1) }.unwrap();
                std::thread::sleep(Duration::from_millis(100));
                assert!(!o.contains(&"liberou") && vivos() > 4 && vivos() <= antes, "{o:?}");
            });
        }
    }

    #[test]
    fn soltar_ainda_espera_a_placa_que_anda_a_tempo() {
        com_espiao(|mut e| {
            // SAFETY: a placa só passa daqui quando a CPU abrir a porta.
            let porta: ID3D12Fence = unsafe { e.disp.CreateFence(0, D3D12_FENCE_FLAG_NONE) }.unwrap();
            unsafe { e.fila().Wait(&porta, 1) }.unwrap();
            pedir(&mut e, 0..4);
            e.quadro().unwrap();
            let (antes, comeco) = (retidas(), Instant::now());
            let abre = std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(150));
                ORDEM.lock().unwrap().push("abriu");
                // SAFETY: idem.
                unsafe { porta.Signal(1) }.unwrap();
            });
            drop(e);
            assert!(comeco.elapsed() >= Duration::from_millis(150));
            abre.join().unwrap();
            let o = ORDEM.lock().unwrap().clone();
            assert!(o[0] == "abriu" && o.iter().filter(|x| **x == "liberou").count() >= 4, "{o:?}");
            assert_eq!(retidas(), antes);
        });
    }

    #[test]
    fn com_a_perda_confirmada_solta_sem_esperar() {
        for no_fim in [true, false] {
            com_espiao(move |mut e| {
                pedir(&mut e, 0..4);
                FALHAM.store(u32::MAX, SeqCst);
                assert!(e.quadro().is_err());
                // A placa de verdade acaba; só depois ela "se perde".
                std::thread::sleep(Duration::from_millis(200));
                (PERDIDO.store(true, SeqCst), CERCA_NO_FIM.store(no_fim, SeqCst));
                let codigo = e.quadro().err().map(|e| e.code());
                assert_eq!(codigo, Some(if no_fim { DXGI_ERROR_DEVICE_HUNG } else { E_FAIL }));
                let antes = retidas();
                drop(e);
                assert!(ORDEM.lock().unwrap().iter().filter(|x| **x == "liberou").count() >= 4);
                assert_eq!(retidas(), antes);
            });
        }
    }

    #[test]
    fn o_relogio_da_fila_nao_conclui_sem_cerca_e_se_recupera() {
        com_espiao(|mut e| {
            let mut vez = |c: u64, falha: u32| {
                pedir(&mut e, c..c + 1);
                // O primeiro sinal de cada envio é o da própria fila.
                (CERCA.store(0, SeqCst), FALHAM.store(falha, SeqCst));
                e.quadro().unwrap();
                let enviado = e.marco.enviado;
                e.marco.esperar(enviado).unwrap();
                *EPOCAS.lock().unwrap()
            };
            assert_eq!(vez(0, 0).0, 1);
            assert_eq!(vez(1, 1).0, 2);
            // O 2 terminou, mas a fila não tem prova: o relógio fica no 1.
            assert_eq!(vez(2, 1), (3, 1));
            assert_eq!(vez(3, 0).0, 4);
            assert!(vez(4, 0).1 >= 4, "não se recuperou");
        });
    }

    #[test]
    fn executar_devolve_o_que_usou_ou_o_prende() {
        com_espiao(|e| {
            let d = e.disp.clone();
            // SAFETY: objetos nossos, num dispositivo vivo.
            let (aloc, lista) = unsafe {
                let aloc: ID3D12CommandAllocator = d.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_COPY).unwrap();
                let lista: ID3D12GraphicsCommandList = d.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_COPY, &aloc, None).unwrap();
                lista.Close().unwrap();
                (aloc, lista)
            };
            let uso = || (buffer(&d, D3D12_HEAP_TYPE_UPLOAD, 64).unwrap(), aloc.clone());
            let liberou = || ORDEM.lock().unwrap().contains(&"liberou");
            let antes = retidas();
            let devolvido = executar(&d, e.fila(), &lista, uso()).unwrap();
            assert!(!liberou() && retidas() == antes);
            drop(devolvido);
            assert!(liberou());
            ORDEM.lock().unwrap().clear();
            (CERCA.store(0, SeqCst), FALHAM.store(u32::MAX, SeqCst));
            assert!(executar(&d, e.fila(), &lista, uso()).is_err());
            assert!(!liberou() && retidas() == antes + 1);
        });
    }
}
