// Prova de requests benignos, pelo XAsync real, fila manual. Nenhuma janela,
// teclado, rede, login ou resposta humana simulada fora desta própria prova.
#include "fruki_ui_host.h"
#include "fruki_ui.h"
#include "fruki_base.h"
#include <array>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <string>

#define CERTO(c) do { if (!(c)) { std::printf("FALHOU %d: %s\n", __LINE__, #c); std::fflush(stdout); std::exit(1); } } while (0)
#define DA(e,v) do { auto h_ = (e); if (h_ != static_cast<decltype(h_)>(v)) { std::printf("FALHOU %d: %s = %08X esperado %08X\n", __LINE__, #e, unsigned(h_), unsigned(v)); std::fflush(stdout); std::exit(1); } } while (0)
using B = XGameUiMessageDialogButton;
using E = XGameUiTextEntryInputScope;

static HRESULT simples(XAsyncBlock* a) {
    return XGameUiShowMessageDialogAsync(a, "Teste Fruki", "Corpo benigno", "Um", nullptr, "Três", B::First, B::Third);
}
static void CALLBACK do_programa(XGameUiCallbackHandle h, XTaskQueueHandle, const char*, const char*, const char*, const char*, const char*, B, B, void*) {
    DA(XGameUiSetMessageDialogUiResponse(h, B::Third), S_OK);
}

int main() {
    DA(XGameRuntimeInitialize(), S_OK);
    XTaskQueueHandle q{};
    DA(XTaskQueueCreate(XTaskQueueDispatchMode::Manual, XTaskQueueDispatchMode::Immediate, &q), S_OK);
    auto bloco = [&] { XAsyncBlock a{}; a.queue = q; return a; };
    auto work = [&] { CERTO(XTaskQueueDispatch(q, XTaskQueuePort::Work, 0)); };
    auto drenar = [&] { while (XTaskQueueDispatch(q, XTaskQueuePort::Work, 0)) {} };
    auto status = [&](XAsyncBlock& a, HRESULT esperado) { DA(XAsyncGetStatus(&a, false), esperado); };
    { auto a = bloco(); DA(simples(&a), E_NOTIMPL); }
    auto g = fruki_ui_host_abrir(); CERTO(g && !fruki_ui_host_abrir());
    FrukiUiPedidoHost p{};
    {
        auto a = bloco(); std::string t="Título", c="Corpo", b="Primeiro";
        DA(XGameUiShowMessageDialogAsync(&a,t.c_str(),c.c_str(),b.c_str(),nullptr,"Terceiro",B::First,B::Third), S_OK);
        t="alterado"; c="alterado"; b="alterado";
        CERTO(!fruki_ui_host_pendente(g)); status(a,E_PENDING); work();
        CERTO(fruki_ui_host_proximo(g,&p)); CERTO(p.tipo==FRUKI_UI_MENSAGEM && p.botoes==5 && !strcmp(p.titulo,"Título") && !strcmp(p.corpo,"Corpo") && !strcmp(p.rotulos[0],"Primeiro"));
        CERTO(!fruki_ui_host_proximo(g,&p)); status(a,E_PENDING);
        DA(fruki_ui_host_responder(g,p.alca,1),E_INVALIDARG); CERTO(fruki_ui_host_aberto(g,p.alca)); status(a,E_PENDING);
        DA(fruki_ui_host_responder(g,p.alca,2),S_OK); CERTO(!fruki_ui_host_aberto(g,p.alca)); status(a,S_OK);
        B r{}; DA(XGameUiShowMessageDialogResult(&a,&r),S_OK); CERTO(r==B::Third);
        DA(fruki_ui_host_responder(g,p.alca,2),E_GAMERUNTIME_INVALID_HANDLE);
    }
    std::puts("PASS mensagem/copias/resposta somente escolha oferecida");
    {
        auto a=bloco(); DA(XGameUiShowErrorDialogAsync(&a,E_FAIL,"erro benigno"),S_OK); work();
        CERTO(fruki_ui_host_proximo(g,&p) && p.tipo==FRUKI_UI_ERRO && p.erro==E_FAIL);
        status(a,E_PENDING); DA(fruki_ui_host_responder(g,p.alca,0),E_INVALIDARG); status(a,E_PENDING);
        DA(fruki_ui_host_responder(g,p.alca,FRUKI_UI_CONFIRMA_ERRO),S_OK); status(a,S_OK); DA(XGameUiShowErrorDialogResult(&a),S_OK);
    }
    std::puts("PASS erro aguarda reconhecimento real");
    for (auto e: {E::Default,E::Password,E::EmailSmtpAddress,E::Url}) {
        auto a=bloco(); DA(XGameUiShowTextEntryAsync(&a,"Teste",nullptr,nullptr,e,5),S_OK); work(); status(a,E_ABORT); CERTO(!fruki_ui_host_pendente(g));
    }
    { auto a=bloco(); DA(XGameUiShowMessageDialogAsync(&a,"Teste","Sem botão",nullptr,nullptr,nullptr,B::First,B::First),S_OK); work(); status(a,E_ABORT); }
    { auto a=bloco(); std::string s(4096,'x'); DA(XGameUiShowMessageDialogAsync(&a,"Teste",s.c_str(),"Ok",nullptr,nullptr,B::First,B::First),S_OK); work(); status(a,E_ABORT); }
    { auto a=bloco(); DA(XGameUiShowMessageDialogAsync(&a,"Login","Confirme sua senha","Prosseguir",nullptr,nullptr,B::First,B::First),S_OK); work(); status(a,E_ABORT); CERTO(!fruki_ui_host_pendente(g)); }
    { auto a=bloco(); DA(XGameUiShowErrorDialogAsync(&a,E_FAIL,"Password prompt"),S_OK); work(); status(a,E_ABORT); CERTO(!fruki_ui_host_pendente(g)); }
    std::puts("PASS escopos de texto/credenciais, excesso e sem botão recusados");
    {
        auto a=bloco(); DA(simples(&a),S_OK); work(); XAsyncCancel(&a); status(a,E_ABORT); CERTO(!fruki_ui_host_proximo(g,&p));
        a=bloco(); DA(simples(&a),S_OK); work(); CERTO(fruki_ui_host_proximo(g,&p)); XAsyncCancel(&a); status(a,E_ABORT); CERTO(!fruki_ui_host_aberto(g,p.alca)); CERTO(!fruki_ui_host_cancelar(g,p.alca));
        a=bloco(); DA(simples(&a),S_OK); work(); CERTO(fruki_ui_host_proximo(g,&p)); CERTO(fruki_ui_host_cancelar(g,p.alca)); status(a,E_ABORT);
    }
    std::puts("PASS cancelamento antes da tela/aberta/fechamento pelo host");
    {
        auto a=bloco(), b=bloco(), c=bloco();
        DA(simples(&a),S_OK); work(); CERTO(fruki_ui_host_proximo(g,&p));
        DA(simples(&b),S_OK); work(); CERTO(!fruki_ui_host_pendente(g));
        DA(simples(&c),S_OK); status(c,E_PENDING); // ainda não despachado!
        fruki_ui_host_fechar(g); status(a,E_ABORT); status(b,E_ABORT); status(c,E_ABORT);
        auto novo=fruki_ui_host_abrir(); CERTO(novo && novo!=g); drenar();
        CERTO(!fruki_ui_host_pendente(novo)); DA(fruki_ui_host_responder(g,p.alca,2),E_GAMERUNTIME_INVALID_HANDLE);
        fruki_ui_host_fechar(g); CERTO(!fruki_ui_host_abrir()); g=novo;
    }
    std::puts("PASS geração fechada aborta ativo/fila/ainda não despachado, sem reaparecer");
    {
        XGameUiUiCallbacks cb{}; cb.context=reinterpret_cast<void*>(static_cast<uintptr_t>(g)); // mesmo cookie não basta
        cb.showMessageDialogCallback=do_programa; DA(XGameUiSetUiCallbacks(&cb,false),S_OK);
        auto a=bloco(); DA(simples(&a),S_OK); fruki_ui_host_fechar(g); status(a,E_PENDING);
        work(); status(a,S_OK); B r{}; DA(XGameUiShowMessageDialogResult(&a,&r),S_OK); CERTO(r==B::Third);
        cb={}; DA(XGameUiSetUiCallbacks(&cb,true),S_OK); g=fruki_ui_host_abrir(); CERTO(g);
    }
    std::puts("PASS fechamento host não cancela handles do programa, mesmo cookie");
    {
        std::array<XAsyncBlock,FRUKI_UI_MAXIMO+1> a{};
        for (auto& x:a) { x.queue=q; DA(simples(&x),S_OK); work(); }
        for (uint32_t i=0;i<FRUKI_UI_MAXIMO;i++) status(a[i],E_PENDING);
        status(a.back(),E_ABORT);
        fruki_ui_host_fechar(g);
        for (auto& x:a) status(x,E_ABORT);
    }
    std::puts("PASS fila limitada sem resposta falsa");
    drenar(); DA(XTaskQueueTerminate(q,false,nullptr,nullptr),S_OK); drenar(); XTaskQueueCloseHandle(q);
    XGameRuntimeUninitialize(); std::puts("FRUKI_UI_HOST_OK");
}
