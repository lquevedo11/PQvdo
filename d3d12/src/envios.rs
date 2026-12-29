use std::collections::{HashMap, VecDeque};
use std::sync::Arc;

use fruki_contrato::{Anel, FrukiClass, Politica};
use fruki_core::fruki_stream::{FrukiQueueError, FrukiStreamScheduler, FrukiUpload};
use windows::Win32::Foundation::{E_INVALIDARG, E_OUTOFMEMORY, HANDLE};
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::DXGI_ERROR_DEVICE_REMOVED;
use windows::core::{Error, Interface, Result};

use crate::apresenta::{buffer, na_textura, no_buffer};
use crate::comum::Nucleo;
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
/// Um pedido só termina quando a placa acaba a cópia: até lá a chave não pode
/// repetir, e ninguém recebe um recurso pela metade.
///
/// shortcut: os dados ficam em memória até a cópia sair; ler direto do arquivo
/// para o buffer quando houver de onde ler.
pub struct Envios {
    nucleo: Arc<Nucleo>,
    disp: ID3D12Device,
    fila: ID3D12CommandQueue,
    lista: ID3D12GraphicsCommandList,
    cerca: ID3D12Fence,
    /// O último valor sinalizado.
    valor: u64,
    subida: ID3D12Resource,
    mapa: *mut u8,
    anel: Anel,
    por_vez: u64,
    agenda: FrukiStreamScheduler,
    trabalhos: HashMap<u64, Trabalho>,
    livres: Vec<ID3D12CommandAllocator>,
    na_placa: VecDeque<Lote>,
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
                fila: disp.CreateCommandQueue(&d)?,
                lista,
                cerca: disp.CreateFence(0, D3D12_FENCE_FLAG_NONE)?,
                valor: 0,
                subida,
                mapa: mapa.cast(),
                anel: Anel::novo(buffer_bytes),
                por_vez,
                agenda: FrukiStreamScheduler::new(max_pedidos, por_vez),
                trabalhos: HashMap::new(),
                livres,
                na_placa: VecDeque::new(),
            })
        }
    }

    /// A fila de cópia, para quem precisa sincronizar com ela.
    pub fn fila(&self) -> &ID3D12CommandQueue {
        &self.fila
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
    /// não de um pedido.
    pub fn quadro(&mut self) -> Result<Passo> {
        let mut passo = Passo::default();
        self.recolher(&mut passo)?;
        if self.agenda.pending() == self.agenda.in_flight() {
            return Ok(passo);
        }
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
                    passo.entregas.push(Entrega { chave: u.key, recurso: Err(e) });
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
            self.anel.fechar(self.valor);
            self.livres.push(alocador);
            return fechou.map(|()| passo);
        }
        self.valor += 1;
        self.anel.fechar(self.valor);
        for (c, _) in &itens {
            self.trabalhos.remove(c);
        }
        // Entra na conta antes do envio: se ele falhar, o `Drop` ainda espera.
        self.na_placa.push_back(Lote { valor: self.valor, alocador, itens });
        // SAFETY: lista fechada; tudo o que ela usa está guardado no lote.
        unsafe {
            self.fila.ExecuteCommandLists(&[Some(self.lista.cast()?)]);
            self.fila.Signal(&self.cerca, self.valor)?;
        }
        Ok(passo)
    }

    fn terminou(&mut self, chave: u64) {
        self.trabalhos.remove(&chave);
        let certo = self.agenda.complete(chave);
        debug_assert!(certo.is_ok(), "{certo:?}");
    }

    fn recolher(&mut self, passo: &mut Passo) -> Result<()> {
        // SAFETY: consulta.
        let ate = unsafe { self.cerca.GetCompletedValue() };
        if ate == u64::MAX {
            // Dispositivo perdido: a cerca pula para o fim sem cópia nenhuma ter
            // terminado, e entregar agora seria entregar lixo.
            // SAFETY: consulta.
            unsafe { self.disp.GetDeviceRemovedReason() }?;
            return Err(Error::from_hresult(DXGI_ERROR_DEVICE_REMOVED));
        }
        self.anel.chegou(ate);
        while self.na_placa.front().is_some_and(|l| l.valor <= ate) {
            let l = self.na_placa.pop_front().expect("visto acima");
            self.livres.push(l.alocador);
            for (chave, r) in l.itens {
                self.terminou(chave);
                passo.entregas.push(Entrega { chave, recurso: Ok(r) });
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
        // A placa ainda pode estar lendo o buffer. Num dispositivo perdido a
        // cerca já está no fim, e a espera volta na hora.
        if let Some(l) = self.na_placa.back() {
            // SAFETY: sem evento, a chamada espera a cerca chegar.
            let _ = unsafe { self.cerca.SetEventOnCompletion(l.valor, HANDLE::default()) };
        }
    }
}
