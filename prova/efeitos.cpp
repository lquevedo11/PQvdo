// O aumento de imagem da FidelityFX como um programa de PC o usa: os cabeçalhos
// e a biblioteca de importação são os oficiais, e a cena é nossa. À mão, porque
// nada da AMD está neste repositório (CONSTRUIR.md diz a versão e de onde vem):
//   clang-cl -nologo -O2 -MT -EHsc -I<SDK>/Kits/FidelityFX prova/efeitos.cpp
//     <SDK>/Kits/FidelityFX/signedbin/amd_fidelityfx_loader_dx12.lib d3d12.lib dxgi.lib -Fe:efeitos.exe
//   efeitos.exe                                     com as DLLs da AMD ao lado
//   fruki.exe programa efeitos.exe efeitos <pasta>  a mesma soma
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <stddef.h>
#include <vector>
#include <api/include/dx12/ffx_api_dx12.h>
#include <upscalers/include/ffx_upscale.h>

// O que o lado da Fruki supõe da disposição (efeitos/src/lib.rs).
static_assert(sizeof(ffxApiHeader) == 16 && offsetof(ffxApiHeader, pNext) == 8, "cabecalho");
static_assert(offsetof(ffxQueryDescGetVersions, createDescType) == 16, "versoes");
static_assert(FFX_API_CREATE_CONTEXT_DESC_TYPE_UPSCALE == 0x10000 && FFX_API_CREATE_CONTEXT_DESC_TYPE_UPSCALE_VERSION == 0x1000b, "criar");
static_assert(FFX_API_CREATE_CONTEXT_DESC_TYPE_BACKEND_DX12 == 2 && FFX_API_BACKEND_ID_XBOX == 0x02000000, "backend");
static_assert(FFX_API_DISPATCH_DESC_TYPE_UPSCALE == 0x10001 && FFX_API_DISPATCH_DESC_TYPE_UPSCALE_GENERATEREACTIVEMASK == 0x10006, "despachar");
static_assert(FFX_API_QUERY_DESC_TYPE_UPSCALE_GETUPSCALERATIOFROMQUALITYMODE == 0x10002 && FFX_API_QUERY_DESC_TYPE_UPSCALE_GETJITTEROFFSET == 0x10005, "consultar");
static_assert(FFX_API_QUERY_DESC_TYPE_UPSCALE_GPU_MEMORY_USAGE == 0x10008 && FFX_API_QUERY_DESC_TYPE_UPSCALE_GET_RESOURCE_REQUIREMENTS == 0x1000a, "consultar");
static_assert(FFX_API_CONFIGURE_DESC_TYPE_UPSCALE_KEYVALUE == 0x10007 && FFX_API_CONFIGURE_DESC_TYPE_GLOBALDEBUG == 7, "configurar");

static const UINT L = 320, A = 180, L2 = 640, A2 = 360, QUADROS = 4;

#define OU_SAIR(x) do { long r_ = (long)(x); if (r_) { printf("ERRO: %s = %#lx\n", #x, r_); return 1; } } while (0)

static void aviso(uint32_t tipo, const wchar_t* m) { printf("  AMD (%u): %ls\n", tipo, m); }

static ID3D12Resource* criar(ID3D12Device* d, D3D12_HEAP_TYPE onde, DXGI_FORMAT f, UINT64 l, UINT a, D3D12_RESOURCE_FLAGS u, D3D12_RESOURCE_STATES e) {
    D3D12_HEAP_PROPERTIES h = {onde};
    D3D12_RESOURCE_DESC r = {};
    r.Dimension = f ? D3D12_RESOURCE_DIMENSION_TEXTURE2D : D3D12_RESOURCE_DIMENSION_BUFFER;
    r.Width = l; r.Height = a; r.DepthOrArraySize = r.MipLevels = 1; r.Format = f; r.SampleDesc.Count = 1;
    r.Layout = f ? D3D12_TEXTURE_LAYOUT_UNKNOWN : D3D12_TEXTURE_LAYOUT_ROW_MAJOR; r.Flags = u;
    ID3D12Resource* o = nullptr;
    d->CreateCommittedResource(&h, D3D12_HEAP_FLAG_NONE, &r, e, nullptr, IID_PPV_ARGS(&o));
    return o;
}

static D3D12_TEXTURE_COPY_LOCATION linear(ID3D12Resource* b, UINT64 em, DXGI_FORMAT f, UINT l, UINT a, UINT ponto) {
    D3D12_TEXTURE_COPY_LOCATION x = {b, D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT};
    x.PlacedFootprint = {em, {f, l, a, 1, (l * ponto + 255) & ~255u}};
    return x;
}
static D3D12_TEXTURE_COPY_LOCATION inteira(ID3D12Resource* t) { return {t, D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX}; }

static void mudar(ID3D12GraphicsCommandList* c, ID3D12Resource* r, D3D12_RESOURCE_STATES de, D3D12_RESOURCE_STATES para) {
    D3D12_RESOURCE_BARRIER b = {};
    b.Transition = {r, D3D12_RESOURCE_BARRIER_ALL_SUBRESOURCES, de, para};
    c->ResourceBarrier(1, &b);
}

static int aumentar(ID3D12Device* d, ffxCreateContextDescUpscale c, uint64_t versao, const char* nome) {
    ffxOverrideVersion esta = {{FFX_API_DESC_TYPE_OVERRIDE_VERSION, c.header.pNext}, versao};
    c.header.pNext = &esta.header;
    ffxContext ctx = nullptr;
    OU_SAIR(ffxCreateContext(&ctx, &c.header, nullptr));
    ffxQueryGetProviderVersion qual = {{FFX_API_QUERY_DESC_TYPE_GET_PROVIDER_VERSION}};
    OU_SAIR(ffxQuery(&ctx, &qual.header));
    FfxApiEffectMemoryUsage mem = {};
    ffxQueryDescUpscaleGetGPUMemoryUsage qm = {{FFX_API_QUERY_DESC_TYPE_UPSCALE_GPU_MEMORY_USAGE}, &mem};
    OU_SAIR(ffxQuery(&ctx, &qm.header));
    int32_t fases = 0;
    ffxQueryDescUpscaleGetJitterPhaseCount qf = {{FFX_API_QUERY_DESC_TYPE_UPSCALE_GETJITTERPHASECOUNT}, L, L2, &fases};
    OU_SAIR(ffxQuery(&ctx, &qf.header));
    printf("em uso: %s, %llu bytes na placa, %d fases\n", qual.versionName, (unsigned long long)mem.totalUsageInBytes, fases);
    if (qual.versionId != versao || strcmp(qual.versionName, nome)) { printf("ERRO: outra versao\n"); return 1; }
    FfxApiEffectMemoryUsage antes = {};
    ffxQueryDescUpscaleGetGPUMemoryUsageV2 q2 = {{FFX_API_QUERY_DESC_TYPE_UPSCALE_GPU_MEMORY_USAGE_V2}, d, c.maxRenderSize, c.maxUpscaleSize, c.flags, &antes};
    ffxQueryDescUpscaleGetResourceRequirements qr = {{FFX_API_QUERY_DESC_TYPE_UPSCALE_GET_RESOURCE_REQUIREMENTS}};
    ffxConfigureDescUpscaleKeyValue kv = {{FFX_API_CONFIGURE_DESC_TYPE_UPSCALE_KEYVALUE}, FFX_API_CONFIGURE_UPSCALE_KEY_FVELOCITYFACTOR};
    float um = 1; kv.ptr = &um;
    // Nem toda versao tem estas tres: mostra-se o codigo.
    unsigned a1 = ffxQuery(&ctx, &q2.header), a2 = ffxQuery(&ctx, &qr.header), a3 = ffxConfigure(&ctx, &kv.header);
    printf("  memoria antes de criar %u, recursos pedidos %u (%#llx), ajuste %u\n", a1, a2, (unsigned long long)qr.required_resources, a3);
    ffxApiHeader estranho = {0x10077};
    unsigned r5 = ffxDispatch(&ctx, &estranho);
    if (!r5) { printf("ERRO: despachou um tipo desconhecido\n"); return 1; }

    const D3D12_RESOURCE_STATES COPIA = D3D12_RESOURCE_STATE_COPY_DEST, LER = D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE, UAV = D3D12_RESOURCE_STATE_UNORDERED_ACCESS;
    const DXGI_FORMAT COR = DXGI_FORMAT_R8G8B8A8_UNORM;
    ID3D12Resource* cor = criar(d, D3D12_HEAP_TYPE_DEFAULT, COR, L, A, D3D12_RESOURCE_FLAG_NONE, COPIA);
    ID3D12Resource* fund = criar(d, D3D12_HEAP_TYPE_DEFAULT, DXGI_FORMAT_R32_FLOAT, L, A, D3D12_RESOURCE_FLAG_NONE, COPIA);
    ID3D12Resource* mov = criar(d, D3D12_HEAP_TYPE_DEFAULT, DXGI_FORMAT_R16G16_FLOAT, L, A, D3D12_RESOURCE_FLAG_NONE, COPIA);
    ID3D12Resource* sai = criar(d, D3D12_HEAP_TYPE_DEFAULT, COR, L2, A2, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, UAV);
    const UINT P = (L * 4 + 255) & ~255u, P2 = (L2 * 4 + 255) & ~255u;
    ID3D12Resource* sobe = criar(d, D3D12_HEAP_TYPE_UPLOAD, DXGI_FORMAT_UNKNOWN, P * A * 3, 1, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_GENERIC_READ);
    ID3D12Resource* desce = criar(d, D3D12_HEAP_TYPE_READBACK, DXGI_FORMAT_UNKNOWN, P2 * A2, 1, D3D12_RESOURCE_FLAG_NONE, COPIA);
    if (!cor || !fund || !mov || !sai || !sobe || !desce) { printf("ERRO: recurso\n"); return 1; }
    BYTE* p = nullptr;
    OU_SAIR(sobe->Map(0, nullptr, (void**)&p));
    memset(p, 0, P * A * 3);
    for (UINT y = 0; y < A; y++) for (UINT x = 0; x < L; x++) {
        BYTE* q = p + y * P + x * 4;
        q[0] = BYTE(40 + x * 160 / L); q[1] = BYTE(40 + y * 160 / A); q[2] = 120; q[3] = 255;
        ((float*)(p + P * A + y * P))[x] = 0.5f;
    }
    sobe->Unmap(0, nullptr);

    D3D12_COMMAND_QUEUE_DESC qd = {D3D12_COMMAND_LIST_TYPE_DIRECT};
    ID3D12CommandQueue* fila; ID3D12CommandAllocator* al; ID3D12GraphicsCommandList* cl; ID3D12Fence* cerca;
    OU_SAIR(d->CreateCommandQueue(&qd, IID_PPV_ARGS(&fila)));
    OU_SAIR(d->CreateCommandAllocator(qd.Type, IID_PPV_ARGS(&al)));
    OU_SAIR(d->CreateCommandList(0, qd.Type, al, nullptr, IID_PPV_ARGS(&cl)));
    OU_SAIR(d->CreateFence(0, D3D12_FENCE_FLAG_NONE, IID_PPV_ARGS(&cerca)));
    HANDLE ev = CreateEventW(nullptr, FALSE, FALSE, nullptr);

    for (UINT i = 0; i < QUADROS; i++) {
        if (i) { OU_SAIR(al->Reset()); OU_SAIR(cl->Reset(al, nullptr)); }
        else {
            ID3D12Resource* t[] = {cor, fund, mov};
            const DXGI_FORMAT f[] = {COR, DXGI_FORMAT_R32_FLOAT, DXGI_FORMAT_R16G16_FLOAT};
            for (UINT k = 0; k < 3; k++) {
                auto para = inteira(t[k]), de = linear(sobe, UINT64(k) * P * A, f[k], L, A, 4);
                cl->CopyTextureRegion(&para, 0, 0, 0, &de, nullptr);
                mudar(cl, t[k], COPIA, LER);
            }
        }
        ffxDispatchDescUpscale u = {{FFX_API_DISPATCH_DESC_TYPE_UPSCALE}};
        ffxQueryDescUpscaleGetJitterOffset qj = {{FFX_API_QUERY_DESC_TYPE_UPSCALE_GETJITTEROFFSET}, (int32_t)i, fases, &u.jitterOffset.x, &u.jitterOffset.y};
        OU_SAIR(ffxQuery(&ctx, &qj.header));
        u.commandList = cl;
        u.color = ffxApiGetResourceDX12(cor, FFX_API_RESOURCE_STATE_COMPUTE_READ);
        u.depth = ffxApiGetResourceDX12(fund, FFX_API_RESOURCE_STATE_COMPUTE_READ);
        u.motionVectors = ffxApiGetResourceDX12(mov, FFX_API_RESOURCE_STATE_COMPUTE_READ);
        u.output = ffxApiGetResourceDX12(sai, FFX_API_RESOURCE_STATE_UNORDERED_ACCESS);
        u.motionVectorScale = {(float)L, (float)A};
        u.renderSize = {L, A}; u.upscaleSize = {L2, A2};
        u.frameTimeDelta = 16.6f; u.preExposure = 1; u.reset = i == 0;
        u.cameraNear = 0.1f; u.cameraFar = 100; u.cameraFovAngleVertical = 1; u.viewSpaceToMetersFactor = 1;
        OU_SAIR(ffxDispatch(&ctx, &u.header));
        if (i + 1 == QUADROS) {
            mudar(cl, sai, UAV, D3D12_RESOURCE_STATE_COPY_SOURCE);
            auto para = linear(desce, 0, COR, L2, A2, 4), de = inteira(sai);
            cl->CopyTextureRegion(&para, 0, 0, 0, &de, nullptr);
        }
        OU_SAIR(cl->Close());
        ID3D12CommandList* ls[] = {cl};
        fila->ExecuteCommandLists(1, ls);
        OU_SAIR(fila->Signal(cerca, i + 1));
        OU_SAIR(cerca->SetEventOnCompletion(i + 1, ev));
        OU_SAIR(WaitForSingleObject(ev, 30000));
    }
    OU_SAIR(d->GetDeviceRemovedReason());

    // A cena é um degradê: aumentada, continua a ser o mesmo degradê.
    OU_SAIR(desce->Map(0, nullptr, (void**)&p));
    unsigned long long soma = 14695981039346656037ull;
    int pior = 0;
    for (UINT y = 0; y < A2; y++) for (UINT x = 0; x < L2; x++) {
        const BYTE* q = p + y * P2 + x * 4;
        for (UINT k = 0; k < 3; k++) soma = (soma ^ q[k]) * 1099511628211ull;
        int e[] = {int(40 + x * 160 / L2) - q[0], int(40 + y * 160 / A2) - q[1], 120 - q[2]};
        for (int k : e) pior = max(pior, abs(k));
    }
    desce->Unmap(0, nullptr);
    OU_SAIR(ffxDestroyContext(&ctx, nullptr));
    IUnknown* todos[] = {cor, fund, mov, sai, sobe, desce, cl, al, cerca, fila};
    for (auto* o : todos) o->Release();
    CloseHandle(ev);
    printf("  imagem: maior erro %d de 255, soma %016llx\n", pior, soma);
    // O contexto não se confere: o manual o diz nulo aqui, e a 2.4.0 não o anula.
    return pior > 6;
}

static int pedidos = 0;
static void* pede(void*, uint64_t n) { pedidos++; return malloc(n); }
static void solta(void*, void* p) { free(p); }

int main() {
    setvbuf(stdout, nullptr, _IONBF, 0);
    ID3D12Device* d = nullptr;
    OU_SAIR(D3D12CreateDevice(nullptr, D3D_FEATURE_LEVEL_11_0, IID_PPV_ARGS(&d)));

    // O que há, e em que versão.
    uint64_t n = 0;
    ffxQueryDescGetVersions v = {{FFX_API_QUERY_DESC_TYPE_GET_VERSIONS}, FFX_API_CREATE_CONTEXT_DESC_TYPE_UPSCALE, d, &n};
    OU_SAIR(ffxQuery(nullptr, &v.header));
    std::vector<uint64_t> ids(n); std::vector<const char*> nomes(n);
    v.versionIds = ids.data(); v.versionNames = nomes.data();
    if (n) OU_SAIR(ffxQuery(nullptr, &v.header));
    printf("versoes para esta placa:");
    for (uint64_t i = 0; i < n; i++) printf(" %s", nomes[i]);
    printf("\n");
    if (!n) { printf("ERRO: nenhuma\n"); return 1; }

    ffxCreateBackendDX12Desc fundo = {{FFX_API_CREATE_CONTEXT_DESC_TYPE_BACKEND_DX12}, d};
    ffxCreateContextDescUpscaleVersion feito = {{FFX_API_CREATE_CONTEXT_DESC_TYPE_UPSCALE_VERSION, &fundo.header}, FFX_UPSCALER_VERSION};
    ffxCreateContextDescUpscale c = {{FFX_API_CREATE_CONTEXT_DESC_TYPE_UPSCALE, &feito.header}};
    c.flags = FFX_UPSCALE_ENABLE_AUTO_EXPOSURE | FFX_UPSCALE_ENABLE_DEBUG_CHECKING;
    c.maxRenderSize = {L, A}; c.maxUpscaleSize = {L2, A2}; c.fpMessage = aviso;

    // O que tem de ser recusado. O Xbox tem outro número, e não é este backend.
    ffxContext nada = nullptr;
    ffxApiHeader estranho = {0x10077}, xbox = {FFX_API_BACKEND_ID_XBOX | 2};
    ffxCreateContextDescUpscale cx = c; cx.header.pNext = &xbox; cx.fpMessage = nullptr;
    unsigned r1 = ffxCreateContext(&nada, &estranho, nullptr), r2 = ffxCreateContext(&nada, nullptr, nullptr);
    unsigned r3 = ffxCreateContext(&nada, &cx.header, nullptr), r4 = ffxQuery(nullptr, &estranho);
    printf("recusas: criar desconhecido %u, sem descritor %u, Xbox %u, consultar desconhecido %u\n", r1, r2, r3, r4);
    if (!r1 || !r2 || !r3 || !r4 || nada) { printf("ERRO: aceitou o que nao podia\n"); return 1; }

    // A DLL sozinha pode aceitar estes; a Fruki responde 6 aos dois, sem chamar o alocador.
    ffxAllocationCallbacks meu = {nullptr, pede, solta};
    ffxCreateBackendDX12Desc outro = {{FFX_API_CREATE_CONTEXT_DESC_TYPE_BACKEND_DX12, &feito.header}, d};
    ffxCreateContextDescUpscale cr = c; cr.header.pNext = &outro.header;
    unsigned r5 = ffxCreateContext(&nada, &c.header, &meu);
    if (!r5) OU_SAIR(ffxDestroyContext(&nada, &meu));
    nada = nullptr;
    unsigned r6 = ffxCreateContext(&nada, &cr.header, nullptr);
    if (!r6) OU_SAIR(ffxDestroyContext(&nada, nullptr));
    printf("alocador do programa %u, chamado %s; descritor repetido %u\n", r5, pedidos ? "sim" : "nao", r6);
    if (r5 && pedidos) { printf("ERRO: recusou e usou o alocador\n"); return 1; }

    float razao = 0;
    uint32_t rl = 0, ra = 0;
    ffxQueryDescUpscaleGetUpscaleRatioFromQualityMode qz = {{FFX_API_QUERY_DESC_TYPE_UPSCALE_GETUPSCALERATIOFROMQUALITYMODE}, FFX_UPSCALE_QUALITY_MODE_PERFORMANCE, &razao};
    ffxQueryDescUpscaleGetRenderResolutionFromQualityMode qs = {{FFX_API_QUERY_DESC_TYPE_UPSCALE_GETRENDERRESOLUTIONFROMQUALITYMODE}, L2, A2, FFX_UPSCALE_QUALITY_MODE_PERFORMANCE, &rl, &ra};
    OU_SAIR(ffxQuery(nullptr, &qz.header));
    OU_SAIR(ffxQuery(nullptr, &qs.header));
    printf("modo desempenho: %.2f, de %ux%u para %ux%u\n", razao, rl, ra, L2, A2);
    if (razao != 2 || rl != L || ra != A) { printf("ERRO\n"); return 1; }

    for (uint64_t i = 0; i < n; i++) if (aumentar(d, c, ids[i], nomes[i])) { printf("ERRO na %s\n", nomes[i]); return 1; }
    unsigned long resta = d->Release();
    printf("referencias ao dispositivo no fim: %lu\n", resta);
    if (resta) { printf("ERRO\n"); return 1; }
    printf("CERTO\n");
    return 0;
}
