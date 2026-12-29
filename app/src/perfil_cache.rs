//! Onde vai o tempo dos nossos dois pipelines, por três caminhos: criar direto,
//! com o nosso cache ainda sem arquivo, e lendo do nosso arquivo. A referência
//! é criar direto: sem ganhar dela, o cache não serve para nada.

use std::fmt::Write as _;
use std::path::Path;
use std::process::ExitCode;
use std::time::{Duration, Instant};

use fruki_d3d12::{envolver, vivos};
use windows::Win32::Graphics::Direct3D12::{ID3D12Device1, ID3D12PipelineState, ID3D12RootSignature};
use windows::core::Interface;

use crate::cache::{Cache, Chave, Etapas, Origem};
use crate::interfaces::{CS, desc_c, desc_g};
use crate::medir::{Falha, R, Sem, certo, pct, sair, us};
use crate::{conferir, placa};

const CAMINHOS: [&str; 3] = ["direto", "sem arquivo", "do arquivo"];
/// Cada caminho pega cada lugar, e na volta vem depois de cada outro, o mesmo tanto.
const ORDENS: [[usize; 3]; 6] = [[0, 1, 2], [2, 1, 0], [1, 2, 0], [0, 2, 1], [2, 0, 1], [1, 0, 2]];
const VOLTAS: usize = 36;
/// Com dois lados iguais, 27 de 36 para um lado qualquer sai por sorte menos de
/// 1 vez em 200.
const MAIORIA: usize = VOLTAS * 3 / 4;

struct Vez {
    total: f64,
    etapas: Vec<(&'static str, f64)>,
}

/// Os dois pipelines, num dispositivo novo.
fn correr(caminho: usize, chave: &Chave, pasta: &Path) -> R<Option<Vez>> {
    let d: ID3D12Device1 = envolver(placa::dispositivo()?, Box::new(Sem))?.cast()?;
    // SAFETY: bytes nossos, e descrições vivas durante as chamadas.
    let raiz: ID3D12RootSignature = unsafe { d.CreateRootSignature(0, CS) }?;
    let (dc, dg) = (desc_c(&raiz), desc_g(&raiz));
    let t = Instant::now();
    let (total, etapas) = if caminho == 0 {
        let mut e = Etapas::default();
        let c = e.medir("criar", || unsafe { d.CreateComputePipelineState::<ID3D12PipelineState>(&dc) });
        let g = e.medir("criar", || unsafe { d.CreateGraphicsPipelineState::<ID3D12PipelineState>(&dg) });
        let total = t.elapsed();
        c?;
        g?;
        (total, e)
    } else {
        let mut c = Cache::abrir(&d, chave.clone(), pasta);
        let psos = (c.computacao(&d, "encher", CS, &dc), c.grafico(&d, "pintar", CS, &dg));
        let total = t.elapsed();
        psos.0?;
        psos.1?;
        if matches!(c.origem, Origem::Sem(_)) {
            return Ok(None);
        }
        let quer = if caminho == 1 { (Origem::Novo, 0, 2) } else { (Origem::Lido, 2, 0) };
        certo((c.origem.clone(), c.lidos, c.novos) == quer, &format!("{}: {:?}, {} lidos e {} criados", CAMINHOS[caminho], c.origem, c.lidos, c.novos))?;
        (total, std::mem::take(&mut c.etapas))
    };
    let mut soma: Vec<(&'static str, f64)> = Vec::new();
    for (n, t) in etapas.0 {
        match soma.iter_mut().find(|e| e.0 == n) {
            Some(e) => e.1 += us(t),
            None => soma.push((n, us(t))),
        }
    }
    let total = us(total);
    soma.push(("o resto", total - soma.iter().map(|e| e.1).sum::<f64>()));
    Ok(Some(Vez { total, etapas: soma }))
}

/// O que os pares da mesma volta dizem de `b` contra `a`.
fn veredito(a: &[f64], b: &[f64]) -> (f64, usize, &'static str) {
    let d: Vec<f64> = a.iter().zip(b).map(|(a, b)| b - a).collect();
    let lentas = d.iter().filter(|d| **d > 0.0).count();
    let diz = match lentas {
        n if n >= MAIORIA => "mais lento",
        _ if d.iter().filter(|d| **d < 0.0).count() >= MAIORIA => "mais rápido",
        _ => "sem diferença que se afirme",
    };
    (pct(&d, 50), lentas, diz)
}

fn tudo(pasta: &Path) -> R<()> {
    let chave = placa::escolhida().and_then(Chave::da_placa).ok_or_else(|| Falha::NaoMede("a placa não diz a versão do driver".to_owned()))?;
    std::fs::create_dir_all(pasta).map_err(|e| e.to_string())?;
    let arquivo = chave.arquivo(pasta);
    if arquivo.exists() {
        std::fs::remove_file(&arquivo).map_err(|e| e.to_string())?;
    }
    // Uma pasta que nunca existe: o caminho sem arquivo não mexe no bom.
    let nenhuma = pasta.join("nenhuma");
    // O arquivo nasce uma vez só, antes de medir. Também é a primeira criação
    // desta corrida: de resto, as três partem do mesmo cache do driver.
    let bytes = {
        let d: ID3D12Device1 = envolver(placa::dispositivo()?, Box::new(Sem))?.cast()?;
        // SAFETY: bytes nossos.
        let raiz: ID3D12RootSignature = unsafe { d.CreateRootSignature(0, CS) }?;
        let mut c = Cache::abrir(&d, chave.clone(), pasta);
        c.computacao(&d, "encher", CS, &desc_c(&raiz))?;
        c.grafico(&d, "pintar", CS, &desc_g(&raiz))?;
        if matches!(c.origem, Origem::Sem(_)) {
            return Err(Falha::NaoMede("o driver não oferece biblioteca de pipelines".to_owned()));
        }
        c.guardar()?
    };
    let mut vezes: [Vec<Vez>; 3] = Default::default();
    let mut csv = "volta,lugar,caminho,etapa,us\n".to_owned();
    for volta in 0..VOLTAS {
        for (lugar, &caminho) in ORDENS[volta % ORDENS.len()].iter().enumerate() {
            let v = correr(caminho, &chave, if caminho == 1 { &nenhuma } else { pasta })?.ok_or_else(|| Falha::NaoMede("o driver deixou de oferecer a biblioteca".to_owned()))?;
            for (n, t) in v.etapas.iter().chain([&("total", v.total)]) {
                let _ = writeln!(csv, "{volta},{lugar},{},{n},{t:.1}", CAMINHOS[caminho]);
            }
            vezes[caminho].push(v);
        }
    }
    std::fs::write(pasta.join("cache.csv"), csv).map_err(|e| e.to_string())?;
    certo(vivos() == 0, "sobrou objeto vivo")?;

    println!("2 pipelines nossos, {VOLTAS} voltas, dispositivo novo em cada vez; o driver deu {bytes} bytes de biblioteca");
    println!("mediana em us (menor a maior):");
    for (nome, v) in CAMINHOS.iter().zip(&vezes) {
        let linha = |n: &str, t: Vec<f64>| println!("  {nome:12} {n:20} {:>8.0} ({:.0} a {:.0})", pct(&t, 50), pct(&t, 0), pct(&t, 100));
        for (i, (n, _)) in v[0].etapas.iter().enumerate() {
            linha(n, v.iter().map(|v| v.etapas[i].1).collect());
        }
        linha("TOTAL", v.iter().map(|v| v.total).collect());
    }
    let totais = vezes.each_ref().map(|v| v.iter().map(|v| v.total).collect::<Vec<_>>());
    for (a, b) in [(0, 1), (0, 2), (1, 2)] {
        let (d, lentas, diz) = veredito(&totais[a], &totais[b]);
        println!("{} contra {}: {d:+.0} us na mediana dos pares, mais lento em {lentas} de {VOLTAS}: {diz}", CAMINHOS[b], CAMINHOS[a]);
    }
    println!("vale para o driver com o cache dele já cheio, que não se apaga daqui; não diz nada do primeiro uso da vida");
    Ok(())
}

pub fn rodar(pasta: &Path) -> ExitCode {
    conferir::limite(Duration::from_secs(120));
    sair(tudo(pasta), "cache")
}

#[cfg(test)]
mod provas {
    use super::*;

    #[test]
    fn a_ordem_e_justa_e_o_veredito_exige_maioria() {
        for c in 0..3 {
            for lugar in 0..3 {
                assert_eq!(ORDENS.iter().filter(|o| o[lugar] == c).count(), 2);
            }
        }
        assert_eq!(VOLTAS % ORDENS.len(), 0);
        let a = vec![100.0; VOLTAS];
        let com = |n: usize| (0..VOLTAS).map(|i| if i < n { 110.0 } else { 90.0 }).collect::<Vec<_>>();
        assert_eq!(veredito(&a, &com(MAIORIA)), (10.0, MAIORIA, "mais lento"));
        assert_eq!(veredito(&a, &com(VOLTAS - MAIORIA)).2, "mais rápido");
        assert_eq!(veredito(&a, &com(VOLTAS / 2)).2, "sem diferença que se afirme");
        assert_eq!(veredito(&a, &com(MAIORIA - 1)).2, "sem diferença que se afirme");
        // Iguais não contam como mais rápido nem mais lento.
        assert_eq!(veredito(&a, &a).2, "sem diferença que se afirme");
    }
}
