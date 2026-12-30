//! Geometria original da Fruki, independente de ABI ou formato de um driver.
//! Triângulos sem índice; cada instância aponta para este mesmo conjunto.

#[derive(Debug, Clone, Copy)]
pub struct InstanciaRaios {
    /// Matriz afim 3 x 4, em ordem de linhas (a última coluna é a translação).
    pub transformacao: [f32; 12],
    pub id: u32,
    pub mascara: u8,
}

impl InstanciaRaios {
    pub fn identidade(id: u32) -> Self {
        Self { transformacao: [1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1., 0.], id, mascara: u8::MAX }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum ErroGeometria {
    Vertices,
    Instancias,
    Transformacao,
    Id,
}

/// Validação antes de qualquer alocação ou chamada ao driver. Não aceita
/// endereços GPU externos, dados serializados ou transformações singulares.
pub(crate) fn validar(vertices: &[[f32; 3]], instancias: &[InstanciaRaios]) -> Result<(), ErroGeometria> {
    if vertices.is_empty() || vertices.len() % 3 != 0
        || vertices.len() / 3 > (1 << 29)
        || u32::try_from(vertices.len()).is_err()
        || vertices.iter().flatten().any(|v| !v.is_finite())
    {
        return Err(ErroGeometria::Vertices);
    }
    if instancias.is_empty() || instancias.len() > (1 << 24) {
        return Err(ErroGeometria::Instancias);
    }
    for i in instancias {
        if i.id >= (1 << 24) {
            return Err(ErroGeometria::Id);
        }
        let t = i.transformacao.map(f64::from);
        // Precisão maior para não transformar matrizes válidas em singulares
        // por estouro no cálculo do determinante em f32.
        let d = t[0] * (t[5]*t[10] - t[6]*t[9])
              - t[1] * (t[4]*t[10] - t[6]*t[8])
              + t[2] * (t[4]*t[9] - t[5]*t[8]);
        if t.iter().any(|n| !n.is_finite()) || !d.is_finite() || d == 0. {
            return Err(ErroGeometria::Transformacao);
        }
    }
    Ok(())
}

#[cfg(test)]
mod testes {
    use super::*;
    const V: [[f32; 3]; 3] = [[0., 0., 0.], [1., 0., 0.], [0., 1., 0.]];

    #[test]
    fn triangulos_e_instancias_validos() {
        let a = InstanciaRaios::identidade(0);
        let mut b = InstanciaRaios::identidade(0xff_ffff);
        b.transformacao[3] = 2.;
        b.mascara = 0;
        assert_eq!(validar(&V, &[a, b]), Ok(()));
    }
    #[test]
    fn rejeita_vertices_e_instancias_invalidos() {
        let a = InstanciaRaios::identidade(0);
        assert_eq!(validar(&[], &[a]), Err(ErroGeometria::Vertices));
        assert_eq!(validar(&V[..2], &[a]), Err(ErroGeometria::Vertices));
        assert_eq!(validar(&[[f32::NAN, 0., 0.], V[1], V[2]], &[a]), Err(ErroGeometria::Vertices));
        assert_eq!(validar(&V, &[]), Err(ErroGeometria::Instancias));
        assert_eq!(validar(&V, &[InstanciaRaios::identidade(1 << 24)]), Err(ErroGeometria::Id));
    }
    #[test]
    fn rejeita_transformacao_singular_ou_infinita() {
        let mut a = InstanciaRaios::identidade(0);
        a.transformacao[0] = 0.;
        assert_eq!(validar(&V, &[a]), Err(ErroGeometria::Transformacao));
        a.transformacao[0] = 1.;
        a.transformacao[7] = f32::INFINITY;
        assert_eq!(validar(&V, &[a]), Err(ErroGeometria::Transformacao));
    }
}
