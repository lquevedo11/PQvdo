// The place of a point's three numbers in a long list, from the float the title reckons it with: exact up to 2^24 as it is, and up to 2^25 the
// multiple of three next to it (crates/fruki-shader/src/emit/thirds.rs says why).
uint whole_thirds(float place) {
    uint at = uint(place);
    return at < 0x1000000u ? at : (at + 1u) / 3u * 3u;
}
