# E-Nose Signal Lab V2.0

Workstation SPS, Teknik Instrumentasi, Fakultas Vokasi ITS. Dosen pengampu Ahmad Radhy, S.Si., M.Si.

## Menjalankan aplikasi

Jalankan dari folder ini dengan PowerShell. Di mesin pengembangan, launcher dapat menggunakan lingkungan Python yang sudah disiapkan. Pada mesin lain, buat lingkungan Python 3.11+ terlebih dahulu.

Catatan: Apabila file yang tersedia pada repository belum mencakup seluruh kebutuhan aplikasi atau kurang optimal untuk menjalankan sistem, pengguna dapat mengakses paket aplikasi yang lebih lengkap melalui bagian Releases pada repository ini. Bagian tersebut menyediakan keseluruhan file dashboard beserta file pendukung dan hasil pengujian yang diperlukan.

```powershell
python -m venv .venv
.\.venv\Scripts\python.exe -m pip install -r requirements.txt
.\run_gui.ps1 -DatasetPath "D:\SPS TUBES\Datasets.zip"
```

Launcher menerima folder Datasets yang telah diekstrak. Gunakan `-Build` untuk membangun ulang dengan Cargo. Gunakan `-PythonExe` untuk memilih interpreter.

## Alur

Pilih dataset, rekaman, dan kanal. Dataset Explorer menampilkan sumber dan bentuk data. Data Quality menerapkan cleaning yang dapat diatur. Digital Filter Lab menggunakan hasil cleaning, menampilkan residual dan diagnostik respons, serta menyediakan perbandingan filter. Export Results menjalankan filter aktif dan membuat folder baru di `exports`.

Python menjalankan perhitungan dan ekspor. Rust mengelola kontrol, rendering, serta pertukaran JSON per baris melalui worker persisten. Respons lama disaring dengan ID permintaan dan generasi dataset. Data mentah disimpan terpisah dari hasil cleaning.

Pork mempertahankan kode S000–S100. Modul merujuk persentase babi, sementara dokumentasi dataset menyebut gram sapi pada campuran tengah dan menjelaskan komposisi ekstrem secara terpisah. Aplikasi mempertahankan kode sumber untuk menghindari konversi yang ambigu. Untuk Polymer periode nominal 30 s berasal dari modul. Sumbu Staircase berasal dari dokumentasi workbook dan mewakili 2.6–5.4 V. Aliran Fruit tetap terpisah sampai penggabungan fitur berdasarkan sample_id dan label. Dataset Mixed Waveforms hanya memuat matriks gelombang tanpa membaca label target.

Gunakan `run_tests.ps1` untuk pengujian Python, pengujian Rust, Clippy, dan build release. Lihat laporan verifikasi untuk hasil aktual pada paket ini.


## Provenansi dan perilaku analisis

- Beef menggunakan menit asli workbook. Regresi memakai segmen TVC konstan yang tidak tumpang tindih dan GroupKFold dengan satu potongan daging ditahan per fold.
- Pork memiliki 300 file yang sesuai dengan periode nominal 2 s dan 120 file S010/S090 dengan panjang 120 baris. File 120 baris memakai indeks sampel karena hubungan antara panjang file dan durasi yang dilaporkan belum terverifikasi. Analisis klasifikasi memakai jendela 60 baris dan fitur dalam domain sampel untuk semua kelas. Nama file digunakan sebagai identitas eksperimen dan gelombang yang identik disatukan dalam grup. Identitas subjek lintas file tidak tercantum.
- Calibration mempertahankan sumbu timestamp per rekaman. Jika langkah aktual tidak konsisten dengan 1 s, filter Hz dan analisis spektral dinonaktifkan untuk rekaman itu. Koreksi batch dilatih per sensor menggunakan bagian awal dari ulangan masing-masing bahan dan konsentrasi. Evaluasi menggunakan ulangan yang ditahan dan pasangan nilai yang tersedia di kedua batch.
- Fruit menyimpan rekaman terpisah per stream, sampel, dan label. Stream tanpa label dapat dieksplorasi. Penggabungan fitur memerlukan MOS, NIR, dan kecocokan ID serta label. AUC pada aliran asinkron mengabaikan interval yang melebihi lima kali median langkah positif.
- Data Quality memungkinkan pemberian batas fase berdasarkan indeks yang ditentukan pengguna. Batas ini tersimpan dalam hasil audit tahap aktif. Frequency Analysis dan Feature Analysis dapat menggunakan trace Cleaned atau hasil filter aktif. Feature CSV dalam ekspor berasal dari trace Filtered.
- Koefisien DFT diverifikasi secara langsung pada blok hingga 128 titik. Parseval dilaporkan untuk FFT berjendela penuh. Respons filter terpusat merepresentasikan bagian interior sinyal. Perlakuan batas reflect dapat menghasilkan perilaku lokal yang berbeda.

Referensi ilmiah yang tersedia adalah modul SPS dan dokumentasi masing-masing dataset dalam arsip. Slide akademik terpisah yang dirujuk dalam spesifikasi tidak disertakan dalam lampiran.


Untuk menguji pergantian kedelapan dataset melalui worker, berikan folder Datasets yang sudah diekstrak melalui parameter -DatasetPath pada run_tests.ps1.

## Gnuplot dari VS Code

Buka folder proyek dengan **File → Open Folder**. Jalankan **Tasks: Run Task** dari Command Palette.

- **E-Nose: Buka aplikasi** membuka workstation. **Export Results** menambahkan `signal-gnuplot.svg` dan `signal-gnuplot.png` saat Gnuplot tersedia.
- **E-Nose: Plot CSV dengan Gnuplot** membuat ulang grafik dari folder ekspor. Gunakan `example-export` untuk contoh Beef MQ135 atau masukkan path folder hasil ekspor lain.

Pencarian executable menggunakan `ENOSE_GNUPLOT`, PATH, lalu lokasi instalasi Gnuplot di drive D pada komputer ini. PNG Gnuplot berukuran 2.700 × 1.200 piksel dengan metadata 300 DPI.

## Warna dashboard dan pemulihan koneksi

Pilih Indigo, Teal, atau Plum lewat pemilih warna di header. Indigo menjadi warna awal. Palet dashboard mengubah header, sidebar, dan area kerja. Warna kurva tetap menunjukkan perannya sebagai Raw, Cleaned, Filtered, atau Residual.

Jika Python terputus, klik Reconnect di header. Jika rekaman tidak memiliki interval sampling yang terverifikasi dan seragam, kontrol analisis spektrum akan menampilkan alasan dan tombol eksekusinya dinonaktifkan.

## Versi pembanding 3D di drive D

Klik dua kali Buka-E-Nose.cmd atau jalankan task E-Nose: Buka aplikasi dari VS Code. Launcher memakai dataset yang sudah diekstrak di instalasi E-Nose sebelumnya pada drive D serta runtime Python yang telah disiapkan pada komputer ini.

Di halaman Export Results, klik Export files, lalu gunakan Simpan PNG, Simpan SVG, atau Simpan Semua (.zip). Dialog Windows memungkinkan pemilihan nama dan folder tujuan. Pratinjau menampilkan PNG Gnuplot jika tersedia, dengan cadangan grafik dari Matplotlib.

Tombol simpan berwarna biru saat file siap disimpan. Tombol yang dipilih meredup selama dialog dan proses penyalinan berlangsung. Status Tersimpan muncul setelah file berhasil disalin. Jika dibatalkan atau gagal pada percobaan pertama, tombol kembali berwarna untuk dicoba lagi.
