// A prova do `d3d12/src/raios.rs`: um raio por ponto, e o que ele acertou.
RaytracingAccelerationStructure cena : register(t0);
RWStructuredBuffer<uint> saida : register(u0);

[RootSignature("SRV(t0), UAV(u0)")]
[numthreads(64, 1, 1)]
void Lancar(uint3 id : SV_DispatchThreadID) {
    RayDesc r;
    r.Origin = float3((id.x % 16 + 0.5) * 0.375, (id.x / 16 + 0.5) * 0.25, -1);
    r.Direction = float3(0, 0, 1);
    r.TMin = 0;
    r.TMax = 100;
    RayQuery<RAY_FLAG_NONE> q;
    q.TraceRayInline(cena, RAY_FLAG_NONE, 0xff, r);
    q.Proceed();
    saida[id.x] = q.CommittedStatus() == COMMITTED_TRIANGLE_HIT ? q.CommittedInstanceID() * 256 + (uint)round(q.CommittedRayT()) : 0;
}
