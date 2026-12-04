- **近軸ガウスビームの x の断面**: `gaussian-beam --orientation x` がトロイダル面・円柱面などの回転対称でない系でも XZ 面の近軸の
  曲率で運ぶ（OpticStudio の Paraxial Gaussian Beam の X-Direction。以前は回転対称の系だけ）。Rust は
  `lensbench_analysis::gauss::gauss_section`・`lensbench_core::System::ptrace_section`
