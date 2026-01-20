#!/bin/bash
set -euo pipefail

PROJECT_ROOT="$(cd "$(dirname "$0")/.." && pwd)"
PERF_DIR="$PROJECT_ROOT/perf-output"

RED='\033[0;31m'
GREEN='\033[0;32m'
YELLOW='\033[1;33m'
BLUE='\033[0;34m'
NC='\033[0m'

usage() {
    cat << EOF
Usage: $(basename "$0") [OPTIONS] [BACKEND]

Profile emacs-vtermrs backends using perf and generate flamegraphs.

BACKENDS:
    libvtermrs    Profile libvtermrs (Rust) backend only
    wezterm       Profile wezterm backend only
    alacritty     Profile alacritty backend only
    all           Profile all available backends (default)

OPTIONS:
    -h, --help          Show this help message
    -o, --output DIR    Output directory (default: ./perf-output)
    -f, --flamegraph    Generate flamegraph SVG (requires inferno)
    -s, --stat          Run perf stat instead of record
    -i, --interceptor   Profile OSC interceptor benchmarks
    --no-build          Skip cargo build step

EXAMPLES:
    $(basename "$0")                      # Profile all backends
    $(basename "$0") -f libvtermrs        # Profile libvtermrs and generate flamegraph
    $(basename "$0") -s all               # Run perf stat on all backends
    $(basename "$0") -i                   # Profile OSC interceptor

REQUIREMENTS:
    - Linux with perf installed
    - For flamegraphs: cargo install inferno
    - Kernel perf permissions: echo -1 | sudo tee /proc/sys/kernel/perf_event_paranoid
EOF
    exit 0
}

BACKEND="all"
OUTPUT_DIR="$PERF_DIR"
GENERATE_FLAMEGRAPH=false
PERF_STAT=false
SKIP_BUILD=false
RUN_INTERCEPTOR=false
FLAMEGRAPH_TOOL=""

while [[ $# -gt 0 ]]; do
    case $1 in
        -h|--help)
            usage
            ;;
        -o|--output)
            OUTPUT_DIR="$2"
            shift 2
            ;;
        -f|--flamegraph)
            GENERATE_FLAMEGRAPH=true
            shift
            ;;
        -s|--stat)
            PERF_STAT=true
            shift
            ;;
        -i|--interceptor)
            RUN_INTERCEPTOR=true
            shift
            ;;
        --no-build)
            SKIP_BUILD=true
            shift
            ;;
        libvtermrs|wezterm|alacritty|all)
            BACKEND="$1"
            shift
            ;;
        *)
            echo -e "${RED}Unknown option: $1${NC}"
            usage
            ;;
    esac
done

mkdir -p "$OUTPUT_DIR"

check_perf() {
    if ! command -v perf &> /dev/null; then
        echo -e "${RED}[ERROR] perf not found. Install linux-tools-common or perf package.${NC}"
        exit 1
    fi

    if [ -f /proc/sys/kernel/perf_event_paranoid ]; then
        PARANOID=$(cat /proc/sys/kernel/perf_event_paranoid)
        if [ "$PARANOID" -gt 1 ]; then
            echo -e "${YELLOW}[WARN] perf_event_paranoid=$PARANOID. For full profiling:${NC}"
            echo -e "${YELLOW}       echo -1 | sudo tee /proc/sys/kernel/perf_event_paranoid${NC}"
        fi
    fi
}

check_flamegraph_tools() {
    if $GENERATE_FLAMEGRAPH; then
        if command -v inferno-flamegraph &> /dev/null; then
            FLAMEGRAPH_TOOL="inferno"
            echo -e "${GREEN}[INFO] Using inferno for flamegraph generation${NC}"
        elif command -v flamegraph.pl &> /dev/null; then
            FLAMEGRAPH_TOOL="flamegraph-pl"
            echo -e "${GREEN}[INFO] Using flamegraph.pl for flamegraph generation${NC}"
        else
            echo -e "${YELLOW}[WARN] No flamegraph tool found. Install with:${NC}"
            echo -e "${YELLOW}       cargo install inferno${NC}"
            GENERATE_FLAMEGRAPH=false
        fi
    fi
}

get_features() {
    local backend=$1
    case $backend in
        libvtermrs)
            echo "backend-libvtermrs"
            ;;
        wezterm)
            echo "backend-wezterm"
            ;;
        alacritty)
            echo "backend-alacritty"
            ;;
        all)
            echo "backend-libvtermrs,backend-wezterm,backend-alacritty"
            ;;
    esac
}

build_profiling() {
    if $SKIP_BUILD; then
        echo -e "${YELLOW}[INFO] Skipping build step${NC}"
        return
    fi

    local features
    features=$(get_features "$BACKEND")

    echo -e "${BLUE}[INFO] Building with profiling profile...${NC}"
    echo -e "${BLUE}[INFO] Features: $features${NC}"
    
    cd "$PROJECT_ROOT"
    cargo build --profile profiling --bin backend_bench --no-default-features --features "$features"
}

run_perf_record() {
    local suffix=$1
    local bench_args=$2
    local output_prefix="$OUTPUT_DIR/${suffix}_$(date +%Y%m%d_%H%M%S)"
    local perf_data="${output_prefix}.perf.data"
    
    echo -e "${BLUE}[INFO] Recording perf data...${NC}"
    
    perf record \
        -g \
        --call-graph dwarf,32768 \
        -F 997 \
        -o "$perf_data" \
        -- "$PROJECT_ROOT/target/profiling/backend_bench" $bench_args 2>&1 || true

    echo -e "${GREEN}[INFO] Perf data saved to: $perf_data${NC}"

    echo -e "${BLUE}[INFO] Generating perf report...${NC}"
    perf report -i "$perf_data" --stdio --no-children --percent-limit 1 > "${output_prefix}_report.txt" 2>/dev/null || true
    echo -e "${GREEN}[INFO] Report saved to: ${output_prefix}_report.txt${NC}"

    perf report -i "$perf_data" --stdio --no-children --percent-limit 1 | head -50

    if $GENERATE_FLAMEGRAPH; then
        generate_flamegraph "$perf_data" "${output_prefix}_flamegraph.svg"
    fi
}

run_perf_stat() {
    local suffix=$1
    local bench_args=$2
    local output_prefix="$OUTPUT_DIR/${suffix}_$(date +%Y%m%d_%H%M%S)"
    
    echo -e "${BLUE}[INFO] Running perf stat...${NC}"
    
    perf stat \
        -e cycles,instructions,cache-references,cache-misses,branches,branch-misses,L1-dcache-loads,L1-dcache-load-misses \
        -- "$PROJECT_ROOT/target/profiling/backend_bench" $bench_args 2>&1 | tee "${output_prefix}_stat.txt"

    echo -e "${GREEN}[INFO] Stats saved to: ${output_prefix}_stat.txt${NC}"
}

generate_flamegraph() {
    local perf_data=$1
    local svg_output=$2
    
    echo -e "${BLUE}[INFO] Generating flamegraph...${NC}"
    
    if [ "$FLAMEGRAPH_TOOL" = "inferno" ]; then
        perf script -i "$perf_data" 2>/dev/null | \
            inferno-collapse-perf 2>/dev/null | \
            inferno-flamegraph > "$svg_output" 2>/dev/null
    else
        perf script -i "$perf_data" 2>/dev/null | \
            stackcollapse-perf.pl 2>/dev/null | \
            flamegraph.pl > "$svg_output" 2>/dev/null
    fi
    
    if [ -f "$svg_output" ] && [ -s "$svg_output" ]; then
        echo -e "${GREEN}[INFO] Flamegraph saved to: $svg_output${NC}"
        echo -e "${GREEN}[INFO] Open in browser: file://$svg_output${NC}"
    else
        echo -e "${YELLOW}[WARN] Flamegraph generation may have failed${NC}"
    fi
}

print_header() {
    echo -e "${BLUE}╔════════════════════════════════════════════════════════════════╗${NC}"
    echo -e "${BLUE}║              EMACS-VTERMRS PERFORMANCE PROFILER                ║${NC}"
    echo -e "${BLUE}╚════════════════════════════════════════════════════════════════╝${NC}"
    echo ""
}

print_header
check_perf
check_flamegraph_tools
build_profiling

BENCH_ARGS=""
SUFFIX="$BACKEND"

if $RUN_INTERCEPTOR; then
    BENCH_ARGS="--interceptor"
    SUFFIX="interceptor"
fi

echo ""
echo -e "${BLUE}═══════════════════════════════════════════════════════════════════${NC}"
echo -e "${BLUE}  Profiling: $SUFFIX${NC}"
echo -e "${BLUE}═══════════════════════════════════════════════════════════════════${NC}"
echo ""

if $PERF_STAT; then
    run_perf_stat "$SUFFIX" "$BENCH_ARGS"
else
    run_perf_record "$SUFFIX" "$BENCH_ARGS"
fi

echo ""
echo -e "${GREEN}╔════════════════════════════════════════════════════════════════╗${NC}"
echo -e "${GREEN}║                    PROFILING COMPLETE                          ║${NC}"
echo -e "${GREEN}╚════════════════════════════════════════════════════════════════╝${NC}"
echo ""
echo -e "${GREEN}Output files in: $OUTPUT_DIR${NC}"
ls -lah "$OUTPUT_DIR"/ 2>/dev/null | tail -10 || true
