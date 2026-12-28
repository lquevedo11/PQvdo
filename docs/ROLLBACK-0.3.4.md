# Voltar da Polar 0.3.4

Os saves e as opções são os mesmos em todas as versões, e cada versão tem a própria pasta. Voltar não apaga nada.

1. Feche o jogo.
2. No launcher, em Versões, clique em "Usar esta" na Polar 0.3.3 ou na 0.3.0.
3. Jogar.

Só o medidor incomoda? Ponha `LARP_PPA_LOG=0` no `larp-ambiente.ini` e o resto fica igual à 0.3.3.

No código: `git revert` do commit "PPA: a causa de cada pausa no log" devolve o comportamento da 0.3.3. As versões antigas continuam nos ramos `polar-0.3.3` (`b0f4677`) e `polar-0.3.0` (`9bd1894`), sem mudança.
