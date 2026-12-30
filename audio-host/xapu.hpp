#pragma once
// FRUKI. As funções da XAPU como a Microsoft as publica, sobre o Host daqui.
// Nomes, ordem dos campos e valores: https://docs.xbox.com/reference/audio/xapu/xapu_members
// É para quem compila a fonte. Não é uma biblioteca do console nem responde por uma.
#include <cstddef>
#include <cstdint>

namespace fruki::xapu {
using HRESULT = std::int32_t;
using HANDLE = void*;
constexpr HRESULT erro(std::uint32_t v) { return static_cast<HRESULT>(v); }

inline constexpr HRESULT S_OK_ = 0;
inline constexpr HRESULT E_NOTIMPL_ = erro(0x80004001);
inline constexpr HRESULT E_POINTER_ = erro(0x80004003);
inline constexpr HRESULT E_OUTOFMEMORY_ = erro(0x8007000E);
inline constexpr HRESULT E_INVALIDARG_ = erro(0x80070057);
inline constexpr HRESULT XAPU_E_QUEUE_FULL = erro(0x8AC81000);
inline constexpr HRESULT XAPU_E_PENDING_RESULTS = erro(0x8AC81001);
inline constexpr HRESULT XAPU_E_INVALID_COMMAND = erro(0x8AC81002);
inline constexpr HRESULT XAPU_E_INVALID_STREAM_INDEX = erro(0x8AC81003);
inline constexpr HRESULT XAPU_E_NO_DEVICE_RESOURCES = erro(0x8AC81004);
inline constexpr HRESULT XAPU_E_ALREADY_ACTIVE = erro(0x8AC81005);
inline constexpr HRESULT XAPU_E_BUFFER_TOO_SMALL = erro(0x8AC81006);
inline constexpr HRESULT XAPU_E_PROCESSING_ERROR = erro(0x8AC81007);
inline constexpr HRESULT XAPU_E_BAD_OPUS_PACKET = erro(0x8AC81008);

enum class XApuProcessType : std::uint32_t { None = 0, DecodeOpus = 1, DecodeConvertOpus = 2, ConvertPCM = 3 };
enum class XApuCommandType : std::uint32_t { None = 0, Activate = 1, Deactivate = 2, Process = 3, Notify = 4, Reset = 5 };
enum class XApuCommandOptions : std::uint32_t { None = 0, SignalOnCompletion = 1, Flush = 2, Decoder = 4 };
// A página descreve mais três opções (entrada e saída separadas por canal, e o
// evento), mas não lhes dá o valor. Aqui não há palpite: são recusadas.
enum class XApuConnectOptions : std::uint32_t { None = 0, DisableFifoOrdering = 1 };
enum class XApuStateOptions : std::uint32_t { None = 0, OutputReady = 1, NeedMoreInput = 2, MoreOutputAvailable = 4, OutputSaturation = 8 };

struct XApuConnectInputParameters {
    XApuProcessType processType;
    std::uint32_t maxStreamCount;
    std::uint32_t maxQueuedCommandsPerStream;
    std::uint32_t baseDataLength;
    std::uint32_t maxFrameCountPerOutput;
    XApuConnectOptions options;
};
struct XApuConnectOutputParameters { void* baseData; HANDLE resultReadyEvent; };
struct XApuCommandId {
    XApuCommandType type;
    std::uint32_t streamIndex;
    std::uint32_t sequence;
    XApuCommandOptions options;
    void* context;
};
struct XApuDecodeConvertActivateCommand {
    XApuCommandId id;
    std::uint32_t channelCount;
    std::uint32_t initializeDataLength;
    void* initializeData;
    float startPitch;
    std::uint32_t processingBufferLength;
    void* processingBuffer;
};
struct XApuDecodeConvertCommand {
    XApuCommandId id;
    float pitchRampRate;
    float targetPitch;
    std::uint32_t firstFrameIndex;
    std::uint32_t frameCount;
    std::uint32_t inputDataLength;
    void* inputData;
    std::uint32_t maxOutputDataLength;
    void* outputData;
};
struct XApuResult {
    XApuCommandId id;
    XApuStateOptions state;
    std::uint64_t stateData;
    std::uint64_t totalExecutionTime;
    HRESULT errorCode;
    std::uint32_t outputFrameCount;
    std::uint32_t outputDataLength;
    void* outputData;
    float currentPitch;
    std::uint32_t inputDataLength;
    void* inputData;
};
struct XApuUtilization { std::uint32_t availableStreamCount; std::uint32_t maximumStreamCount; };
// O tipo do handle não está publicado: opaco, do tamanho de um ponteiro.
using XApuHandle = struct XApuCliente*;

// O que os campos acima dão com o alinhamento natural de x64.
static_assert(sizeof(void*) == 8);
static_assert(sizeof(XApuConnectInputParameters) == 24 && sizeof(XApuConnectOutputParameters) == 16);
static_assert(sizeof(XApuCommandId) == 24 && offsetof(XApuCommandId, context) == 16);
static_assert(sizeof(XApuDecodeConvertActivateCommand) == 56 && offsetof(XApuDecodeConvertActivateCommand, processingBuffer) == 48);
static_assert(sizeof(XApuDecodeConvertCommand) == 72 && offsetof(XApuDecodeConvertCommand, inputData) == 48 && offsetof(XApuDecodeConvertCommand, outputData) == 64);
static_assert(sizeof(XApuResult) == 88 && offsetof(XApuResult, stateData) == 32 && offsetof(XApuResult, outputData) == 64 && offsetof(XApuResult, inputData) == 80);

HRESULT XApuConnect(XApuConnectInputParameters* params, XApuConnectOutputParameters* data, XApuHandle* handle) noexcept;
HRESULT XApuDisconnect(XApuHandle handle) noexcept;
HRESULT XApuEnqueueCommand(XApuHandle handle, XApuCommandId* command, std::uint32_t* totalCommandCount) noexcept;
HRESULT XApuDequeueResult(XApuHandle handle, XApuResult* commandResult) noexcept;
std::uint32_t XApuGetResultCount(XApuHandle handle, std::uint32_t* totalResultCount) noexcept;
HRESULT XApuGetUtilization(XApuProcessType processType, std::uint32_t channelCount, XApuUtilization* utilization) noexcept;
}
