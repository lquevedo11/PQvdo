# Prova controlada de minidump Fruki

Fixture standalone própria, fora do app e do carregador. Não abre jogos, não
aceita PID/handle externo, não altera WER nem privilégios, não transmite dados.
A escrita é desabilitada por padrão. Só existe uma opção explícita
`--dump-prova <pasta absoluta existente e dedicada>`, em volume fixo;
o nome é fixo e CREATE_NEW impede sobrescrita. Uma thread exclusiva gera
MiniDumpNormal apenas do próprio processo cooperante, sem exceção forçada.

O executável e o PDB foram compilados para Windows x64 e o GUID/Age conferem.
A geração do dump ainda precisa ser testada em um ambiente Windows isolado
com ambiente sanitizado e dados fictícios. A prova **não é** coletor de crash
automático: mesmo MiniDumpNormal pode conter bytes de pilha e registradores.
Não executar em sessão com dados pessoais, não enviar o dump nem distribuir
símbolos junto de releases. Não declarar uma captura de falha real até existir
uma exceção/thread própria conhecida, o arquivo e um frame simbolizado.

Construir num diretório próprio, com LLVM e SDK Windows autorizados, usando
a fonte original acima. Não distribuir CRT, SDK nem dumps. Documentação oficial:
https://learn.microsoft.com/windows/win32/api/minidumpapiset/nf-minidumpapiset-minidumpwritedump
