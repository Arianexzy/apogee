use alloy::primitives::Address;

pub fn convert_string_address_to_alloy_address(address: String) -> Address {
    Address::parse_checksummed(address, None).expect("valid checksum")
}
