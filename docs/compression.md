# Compression settings review

## Available settings

The [creation dialog](../src/main.rs) selects a method and passes a typed configuration to the [worker](../src/create.rs). Changing the format or ZIP method selects its Normal preset. Manual adjustments can go beyond the presets.

| Output method | Level range | Fast | Normal | Best |
| --- | --- | --- | --- | --- |
| ZIP Store or plain TAR | None | — | — | — |
| ZIP Deflate or TAR.GZ | 1–9 | 1 | 6 | 9 |
| ZIP Bzip2 or TAR.BZ2 | 1–9 | 1 | 6 | 9 |
| TAR.XZ | 0–9 | 0 | 6 | 9 |
| ZIP Zstandard or TAR.ZST | −7–22 | 1 | 3 | 19 |

Zstandard level 0 uses the library default. Levels above 19 are available manually because of their memory cost. These presets are starting points. The smallest result depends on the input.

Use Deflate for general ZIP sharing and Store for already compressed data. In a local macOS test, bsdtar read Store, Deflate and Bzip2 but rejected Zstandard (method 93). CraftPack read all four. No WinRAR or 7-Zip interoperability test was run.

The ZIP writer reserves ZIP64 space at the classic size limit and earlier for compressed entries to allow for expansion. The large-entry test streams a sparse 4 GiB + 1 byte file through Zstandard and the ZIP reader. CraftPack warns when a source exceeds its separate 4 GiB extraction limit.

The completion summary compares source bytes with the finished archive, including container overhead. Small files can grow. Empty input omits the percentage.
