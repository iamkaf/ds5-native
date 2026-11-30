// mdBook's sidebar toggle is a <label> with button ARIA attributes; it behaves as a button, so say
// so, which also makes those attributes valid.
document.getElementById("mdbook-sidebar-toggle")?.setAttribute("role", "button");
