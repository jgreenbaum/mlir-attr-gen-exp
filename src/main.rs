fn main() 
{
    let spec = mlir_attr_gen::GenSpec {
        dialects: vec![
            ("circt".to_string(), "SV".to_string()),
            ("circt".to_string(), "Comb".to_string()),
            ("circt".to_string(), "HW".to_string()),
            ("circt".to_string(), "LTL".to_string()),
        ],
        out_dir: Some("out_dir".to_string()),
        includes: vec!["../../install-last_llvm_20/include".to_string()],
    };

    spec.generate().unwrap();
    spec.build().unwrap();
}
