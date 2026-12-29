// O módulo de prova: um programa D3D12 comum, em C++, contra o d3d12.h público.
// Sem CRT. Quem o carrega escolhe de quem é o `d3d12.dll`: do sistema ou da Fruki.
// Desenha dois quadros e entrega as imagens; depois segue desenhando enquanto
// quem carregou apresentar. Devolve 0, ou a linha que falhou.
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <d3d12.h>
#include <xinput.h>
#include "cena.h"

extern "C" __declspec(dllimport) void fruki_relato(UINT largura, UINT altura, UINT passo, const void* pontos);
// O tamanho da imagem que quem carregou quer.
extern "C" __declspec(dllimport) void fruki_tamanho(UINT* largura, UINT* altura);
// Põe a imagem, em COPY_SOURCE, na janela de quem carregou. Zero: acabou.
extern "C" __declspec(dllimport) int fruki_apresentar(ID3D12CommandQueue* fila, ID3D12Resource* imagem);
// A placa em que desenhar; emprestada, e nula para a primeira do sistema.
extern "C" __declspec(dllimport) IUnknown* fruki_placa();
// O que o módulo, no lugar de um jogo, viu do controle neste quadro.
extern "C" __declspec(dllimport) void fruki_controle(DWORD resposta, const XINPUT_STATE* estado);
extern "C" int _fltused = 0;
extern "C" void* memset(void* d, int v, size_t n) { for (size_t i = 0; i < n; i++) ((volatile BYTE*)d)[i] = (BYTE)v; return d; }
extern "C" void* memcpy(void* d, const void* o, size_t n) { for (size_t i = 0; i < n; i++) ((volatile BYTE*)d)[i] = ((const BYTE*)o)[i]; return d; }

#define OK(x) if (FAILED(x)) return __LINE__
#define SIM(x) if (!(x)) return __LINE__
// Um ponteiro global: endereço absoluto, para a relocação ter o que corrigir.
static const float cantos[8] = {-1, -1, -1, 1, 1, -1, 1, 1};
const float* volatile vertices = cantos;

static const UINT T = 64, N = 4096;
static UINT L, A;

static D3D12_HEAP_PROPERTIES em(D3D12_HEAP_TYPE t) { D3D12_HEAP_PROPERTIES p = {}; p.Type = t; return p; }
static D3D12_RESOURCE_DESC buffer(UINT64 n, D3D12_RESOURCE_FLAGS f = D3D12_RESOURCE_FLAG_NONE) {
    D3D12_RESOURCE_DESC d = {};
    d.Dimension = D3D12_RESOURCE_DIMENSION_BUFFER; d.Width = n; d.Height = 1; d.DepthOrArraySize = 1; d.MipLevels = 1;
    d.SampleDesc.Count = 1; d.Layout = D3D12_TEXTURE_LAYOUT_ROW_MAJOR; d.Flags = f;
    return d;
}
static D3D12_RESOURCE_DESC imagem(UINT l, UINT a, DXGI_FORMAT x, D3D12_RESOURCE_FLAGS f) {
    D3D12_RESOURCE_DESC d = {};
    d.Dimension = D3D12_RESOURCE_DIMENSION_TEXTURE2D; d.Width = l; d.Height = a; d.DepthOrArraySize = 1; d.MipLevels = 1;
    d.Format = x; d.SampleDesc.Count = 1; d.Flags = f;
    return d;
}
static D3D12_RESOURCE_BARRIER vira(ID3D12Resource* r, D3D12_RESOURCE_STATES de, D3D12_RESOURCE_STATES para) {
    D3D12_RESOURCE_BARRIER b = {};
    b.Type = D3D12_RESOURCE_BARRIER_TYPE_TRANSITION;
    b.Transition.pResource = r; b.Transition.Subresource = D3D12_RESOURCE_BARRIER_ALL_SUBRESOURCES;
    b.Transition.StateBefore = de; b.Transition.StateAfter = para;
    return b;
}

static int prova(ID3D12Device* d, HANDLE evento) {
    // Tudo o que é criado, para soltar no fim.
    struct Dono { IUnknown* o[40]; int n; ~Dono() { while (n) o[--n]->Release(); } } dono; dono.n = 0;
#define CRIA(tipo, nome, chamada) tipo* nome = nullptr; OK(d->chamada); dono.o[dono.n++] = nome
#define SAI(nome) IID_PPV_ARGS(&nome)

    D3D12_COMMAND_QUEUE_DESC qd = {}; qd.Type = D3D12_COMMAND_LIST_TYPE_DIRECT;
    CRIA(ID3D12CommandQueue, fila, CreateCommandQueue(&qd, SAI(fila)));
    qd.Type = D3D12_COMMAND_LIST_TYPE_COPY;
    CRIA(ID3D12CommandQueue, copias, CreateCommandQueue(&qd, SAI(copias)));
    SIM(fila->GetDesc().Type == D3D12_COMMAND_LIST_TYPE_DIRECT && copias->GetDesc().Type == D3D12_COMMAND_LIST_TYPE_COPY);
    CRIA(ID3D12CommandAllocator, aloc, CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT, SAI(aloc)));
    CRIA(ID3D12CommandAllocator, aloc_copia, CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_COPY, SAI(aloc_copia)));
    CRIA(ID3D12Fence, cerca, CreateFence(0, D3D12_FENCE_FLAG_NONE, SAI(cerca)));

    CRIA(ID3D12RootSignature, raiz, CreateRootSignature(0, cs_preencher, sizeof cs_preencher, SAI(raiz)));
    D3D12_COMPUTE_PIPELINE_STATE_DESC cd = {}; cd.pRootSignature = raiz; cd.CS = {cs_preencher, sizeof cs_preencher};
    CRIA(ID3D12PipelineState, encher, CreateComputePipelineState(&cd, SAI(encher)));
    D3D12_INPUT_ELEMENT_DESC canto = {"CANTO", 0, DXGI_FORMAT_R32G32_FLOAT, 0, 0, D3D12_INPUT_CLASSIFICATION_PER_VERTEX_DATA, 0};
    D3D12_GRAPHICS_PIPELINE_STATE_DESC gd = {};
    gd.pRootSignature = raiz; gd.VS = {vs_vertice, sizeof vs_vertice}; gd.PS = {ps_pixel, sizeof ps_pixel};
    gd.BlendState.RenderTarget[0].RenderTargetWriteMask = D3D12_COLOR_WRITE_ENABLE_ALL; gd.SampleMask = ~0u;
    gd.RasterizerState.FillMode = D3D12_FILL_MODE_SOLID; gd.RasterizerState.CullMode = D3D12_CULL_MODE_NONE;
    gd.DepthStencilState.DepthEnable = TRUE; gd.DepthStencilState.DepthWriteMask = D3D12_DEPTH_WRITE_MASK_ALL;
    gd.DepthStencilState.DepthFunc = D3D12_COMPARISON_FUNC_LESS;
    gd.InputLayout = {&canto, 1}; gd.PrimitiveTopologyType = D3D12_PRIMITIVE_TOPOLOGY_TYPE_TRIANGLE;
    gd.NumRenderTargets = 1; gd.RTVFormats[0] = DXGI_FORMAT_R8G8B8A8_UNORM; gd.DSVFormat = DXGI_FORMAT_D32_FLOAT; gd.SampleDesc.Count = 1;
    CRIA(ID3D12PipelineState, pintar, CreateGraphicsPipelineState(&gd, SAI(pintar)));

    D3D12_HEAP_PROPERTIES placa = em(D3D12_HEAP_TYPE_DEFAULT), sobe = em(D3D12_HEAP_TYPE_UPLOAD), desce = em(D3D12_HEAP_TYPE_READBACK);
    D3D12_CLEAR_VALUE cor = {}, fundo = {};
    cor.Format = DXGI_FORMAT_R8G8B8A8_UNORM; cor.Color[2] = 0.5f; cor.Color[3] = 1;
    fundo.Format = DXGI_FORMAT_D32_FLOAT; fundo.DepthStencil.Depth = 1;
    D3D12_RESOURCE_DESC da = imagem(L, A, DXGI_FORMAT_R8G8B8A8_UNORM, D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET);
    D3D12_RESOURCE_DESC dp = imagem(L, A, DXGI_FORMAT_D32_FLOAT, D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL);
    D3D12_RESOURCE_DESC dt = imagem(T, T, DXGI_FORMAT_R8G8B8A8_UNORM, D3D12_RESOURCE_FLAG_NONE);
    CRIA(ID3D12Resource, alvo, CreateCommittedResource(&placa, D3D12_HEAP_FLAG_NONE, &da, D3D12_RESOURCE_STATE_COPY_SOURCE, &cor, SAI(alvo)));
    CRIA(ID3D12Resource, prof, CreateCommittedResource(&placa, D3D12_HEAP_FLAG_NONE, &dp, D3D12_RESOURCE_STATE_DEPTH_WRITE, &fundo, SAI(prof)));
    CRIA(ID3D12Resource, desenho, CreateCommittedResource(&placa, D3D12_HEAP_FLAG_NONE, &dt, D3D12_RESOURCE_STATE_COMMON, nullptr, SAI(desenho)));
    // As cores vivem num bloco, para passar também pelo caminho dos recursos colocados.
    D3D12_HEAP_DESC hd = {}; hd.SizeInBytes = 65536; hd.Properties = placa; hd.Flags = D3D12_HEAP_FLAG_ALLOW_ONLY_BUFFERS;
    CRIA(ID3D12Heap, bloco, CreateHeap(&hd, SAI(bloco)));
    SIM(bloco->GetDesc().SizeInBytes == 65536);
    D3D12_RESOURCE_DESC dc = buffer(N * 4, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS);
    CRIA(ID3D12Resource, cores, CreatePlacedResource(bloco, 0, &dc, D3D12_RESOURCE_STATE_COMMON, nullptr, SAI(cores)));
    D3D12_RESOURCE_DESC dg = buffer(sizeof cantos);
    CRIA(ID3D12Resource, geo, CreateCommittedResource(&placa, D3D12_HEAP_FLAG_NONE, &dg, D3D12_RESOURCE_STATE_COMMON, nullptr, SAI(geo)));

    D3D12_PLACED_SUBRESOURCE_FOOTPRINT ft = {}, fa = {}; UINT64 nt = 0, na = 0;
    d->GetCopyableFootprints(&dt, 0, 1, 0, &ft, nullptr, nullptr, &nt);
    d->GetCopyableFootprints(&da, 0, 1, 0, &fa, nullptr, nullptr, &na);
    D3D12_RESOURCE_DESC du = buffer(nt + sizeof cantos), dv = buffer(na);
    CRIA(ID3D12Resource, envio, CreateCommittedResource(&sobe, D3D12_HEAP_FLAG_NONE, &du, D3D12_RESOURCE_STATE_GENERIC_READ, nullptr, SAI(envio)));
    CRIA(ID3D12Resource, volta, CreateCommittedResource(&desce, D3D12_HEAP_FLAG_NONE, &dv, D3D12_RESOURCE_STATE_COPY_DEST, nullptr, SAI(volta)));

    // O contrato visto de C++: estruturas devolvidas, identidade, recusas.
    D3D12_RESOURCE_DESC lida = desenho->GetDesc();
    SIM(lida.Width == T && lida.Height == T && lida.Format == DXGI_FORMAT_R8G8B8A8_UNORM);
    // O ponteiro que um método devolve em `rax` quando responde uma estrutura:
    // um programa pode ler por ele em vez da própria pilha. Pela posição na tabela.
    D3D12_RESOURCE_DESC posta; D3D12_RESOURCE_ALLOCATION_INFO cabe;
    SIM(((D3D12_RESOURCE_DESC*(*)(void*, void*))(*(void***)desenho)[10])(desenho, &posta) == &posta && posta.Width == T);
    SIM(((void*(*)(void*, void*, UINT, UINT, const void*))(*(void***)d)[25])(d, &cabe, 0, 1, &dt) == &cabe && cabe.SizeInBytes >= T * T * 4);
    D3D12_HEAP_PROPERTIES hp = {}; OK(geo->GetHeapProperties(&hp, nullptr)); SIM(hp.Type == D3D12_HEAP_TYPE_DEFAULT);
    SIM(d->GetResourceAllocationInfo(0, 1, &dt).SizeInBytes >= T * T * 4);
    ID3D12Device* pai = nullptr; OK(alvo->GetDevice(IID_PPV_ARGS(&pai))); SIM(pai == d); pai->Release();
    SIM(d->CreateCommittedResource(&placa, D3D12_HEAP_FLAG_NONE, &dg, D3D12_RESOURCE_STATE_COMMON, nullptr, __uuidof(ID3D12Resource), nullptr) == S_FALSE);
    D3D12_RESOURCE_DESC ruim = dt; ruim.SampleDesc.Count = 0; ID3D12Resource* nada = nullptr;
    SIM(FAILED(d->CreateCommittedResource(&placa, D3D12_HEAP_FLAG_NONE, &ruim, D3D12_RESOURCE_STATE_COMMON, nullptr, IID_PPV_ARGS(&nada))) && !nada);
    ID3D12Pageable* pag[] = {geo, bloco}; OK(d->Evict(2, pag)); OK(d->MakeResident(2, pag));

    BYTE* p = nullptr; OK(envio->Map(0, nullptr, (void**)&p));
    for (UINT y = 0; y < T; y++) for (UINT x = 0; x < T; x++) {
        UINT v = ((x / 8 + y / 8) & 1) ? 0xff20c0ffu : (0xff000000u | (x * 4) << 16 | (y * 4) << 8);
        memcpy(p + ft.Footprint.RowPitch * y + 4 * x, &v, 4);
    }
    const float* v0 = vertices; memcpy(p + nt, v0, sizeof cantos);
    envio->Unmap(0, nullptr);

    D3D12_DESCRIPTOR_HEAP_DESC e = {}; e.NumDescriptors = 1;
    e.Type = D3D12_DESCRIPTOR_HEAP_TYPE_RTV; CRIA(ID3D12DescriptorHeap, h_alvo, CreateDescriptorHeap(&e, SAI(h_alvo)));
    e.Type = D3D12_DESCRIPTOR_HEAP_TYPE_DSV; CRIA(ID3D12DescriptorHeap, h_prof, CreateDescriptorHeap(&e, SAI(h_prof)));
    e.Type = D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV; e.Flags = D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE; e.NumDescriptors = 4;
    CRIA(ID3D12DescriptorHeap, h_vis, CreateDescriptorHeap(&e, SAI(h_vis)));
    SIM(h_vis->GetDesc().NumDescriptors == 4);
    UINT passo = d->GetDescriptorHandleIncrementSize(e.Type);
    D3D12_CPU_DESCRIPTOR_HANDLE rtv = h_alvo->GetCPUDescriptorHandleForHeapStart(), dsv = h_prof->GetCPUDescriptorHandleForHeapStart(), vis = h_vis->GetCPUDescriptorHandleForHeapStart();
    D3D12_GPU_DESCRIPTOR_HANDLE vis_g = h_vis->GetGPUDescriptorHandleForHeapStart();
    vis.ptr += 3 * passo; vis_g.ptr += 3 * passo;
    d->CreateRenderTargetView(alvo, nullptr, rtv); d->CreateDepthStencilView(prof, nullptr, dsv); d->CreateShaderResourceView(desenho, nullptr, vis);

    // Subida pela fila de cópia; a gráfica espera por ela na placa.
    CRIA(ID3D12GraphicsCommandList, lc, CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_COPY, aloc_copia, nullptr, SAI(lc)));
    D3D12_TEXTURE_COPY_LOCATION para = {}, de = {};
    para.pResource = desenho; para.Type = D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX;
    de.pResource = envio; de.Type = D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT; de.PlacedFootprint = ft;
    lc->CopyTextureRegion(&para, 0, 0, 0, &de, nullptr);
    lc->CopyBufferRegion(geo, 0, envio, nt, sizeof cantos);
    OK(lc->Close());
    ID3D12CommandList* ec[] = {lc}; copias->ExecuteCommandLists(1, ec);
    OK(copias->Signal(cerca, 1)); OK(fila->Wait(cerca, 1));

    CRIA(ID3D12GraphicsCommandList, l, CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, aloc, encher, SAI(l)));
    SIM(l->GetType() == D3D12_COMMAND_LIST_TYPE_DIRECT);
    float extra = 0;
    for (UINT q = 0;; q++) {
        if (q) { OK(aloc->Reset()); OK(l->Reset(aloc, encher)); }
        struct { UINT semente; float giro; UINT lado, sobra; } k = {77 + (q < 2 ? q : 0), q < 2 ? 0.4f + q : q * 0.01f + extra, L / 8, 0};
        // Computação: enche as cores.
        D3D12_RESOURCE_BARRIER b = vira(cores, D3D12_RESOURCE_STATE_COMMON, D3D12_RESOURCE_STATE_UNORDERED_ACCESS);
        l->ResourceBarrier(1, &b);
        l->SetComputeRootSignature(raiz);
        l->SetComputeRoot32BitConstants(0, 4, &k, 0);
        l->SetComputeRootUnorderedAccessView(1, cores->GetGPUVirtualAddress());
        l->Dispatch(N / 64, 1, 1);
        D3D12_RESOURCE_BARRIER antes[3] = {};
        antes[0].Type = D3D12_RESOURCE_BARRIER_TYPE_UAV; antes[0].UAV.pResource = cores;
        antes[1] = vira(cores, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE);
        antes[2] = vira(alvo, D3D12_RESOURCE_STATE_COPY_SOURCE, D3D12_RESOURCE_STATE_RENDER_TARGET);
        l->ResourceBarrier(3, antes);
        // Desenho: três quadrados girados, com profundidade, textura e cores.
        l->OMSetRenderTargets(1, &rtv, FALSE, &dsv);
        l->ClearRenderTargetView(rtv, cor.Color, 0, nullptr);
        l->ClearDepthStencilView(dsv, D3D12_CLEAR_FLAG_DEPTH, 1, 0, 0, nullptr);
        D3D12_VIEWPORT vp = {0, 0, (float)L, (float)A, 0, 1}; D3D12_RECT rc = {0, 0, (LONG)L, (LONG)A};
        l->RSSetViewports(1, &vp); l->RSSetScissorRects(1, &rc);
        l->SetPipelineState(pintar); l->SetGraphicsRootSignature(raiz); l->SetDescriptorHeaps(1, &h_vis);
        l->SetGraphicsRoot32BitConstants(0, 4, &k, 0);
        l->SetGraphicsRootShaderResourceView(2, cores->GetGPUVirtualAddress());
        l->SetGraphicsRootDescriptorTable(3, vis_g);
        D3D12_VERTEX_BUFFER_VIEW vb = {geo->GetGPUVirtualAddress(), sizeof cantos, 8};
        l->IASetVertexBuffers(0, 1, &vb); l->IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP);
        l->DrawInstanced(4, 3, 0, 0);
        D3D12_RESOURCE_BARRIER fim[2] = {
            vira(alvo, D3D12_RESOURCE_STATE_RENDER_TARGET, D3D12_RESOURCE_STATE_COPY_SOURCE),
            vira(cores, D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE, D3D12_RESOURCE_STATE_COMMON)};
        l->ResourceBarrier(2, fim);
        para.pResource = volta; para.Type = D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT; para.PlacedFootprint = fa;
        de = {}; de.pResource = alvo; de.Type = D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX;
        l->CopyTextureRegion(&para, 0, 0, 0, &de, nullptr);
        OK(l->Close());
        ID3D12CommandList* eg[] = {l}; fila->ExecuteCommandLists(1, eg);
        int segue = q < 2 || fruki_apresentar(fila, alvo);
        OK(fila->Signal(cerca, 2 + q)); OK(cerca->SetEventOnCompletion(2 + q, evento));
        SIM(WaitForSingleObject(evento, 20000) == WAIT_OBJECT_0);
        SIM(cerca->GetCompletedValue() == 2 + q); OK(d->GetDeviceRemovedReason());
        if (!segue) return 0;
        if (q >= 2) {
            // O direcional esquerdo gira a cena.
            XINPUT_STATE x = {}; DWORD r = XInputGetState(0, &x);
            fruki_controle(r, &x);
            extra += x.Gamepad.sThumbLX * (0.1f / 32768);
            continue;
        }
        const void* pontos = nullptr; OK(volta->Map(0, nullptr, (void**)&pontos));
        fruki_relato(L, A, fa.Footprint.RowPitch, pontos);
        D3D12_RANGE nao = {0, 0}; volta->Unmap(0, &nao);
    }
}

extern "C" int Principal() {
    fruki_tamanho(&L, &A);
    ID3D12Device* d = nullptr;
    OK(D3D12CreateDevice(fruki_placa(), D3D_FEATURE_LEVEL_11_0, IID_PPV_ARGS(&d)));
    HANDLE evento = CreateEventW(nullptr, FALSE, FALSE, nullptr); SIM(evento);
    int r = prova(d, evento);
    CloseHandle(evento); d->Release();
    return r;
}
