use alloy::sol;

sol! {
  #[sol(rpc)]
  interface IERC20 {
    function balanceOf(address account) external view returns (uint256);
    function decimals() public view virtual  returns (uint8);
    function approve(address spender, uint256 amount) external returns (bool);
    function allowance(address owner, address spender) external view returns (uint256);
  }
}
