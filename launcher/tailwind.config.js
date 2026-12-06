import scrollbar from "tailwind-scrollbar";
/** @type {import('tailwindcss').Config} */
export default {
  content: ["./index.html", "./src/**/*.{ts,tsx}"],
  theme: {
    extend: {
      colors: {
        base: "#07090f",
        surface: "#0b1020",
        raised: "#121a30",
        accent: { DEFAULT: "#2f6bff", hover: "#5b8cff" },
      },
      borderRadius: { card: "1rem", ctl: "0.75rem" },
      boxShadow: {
        glow: "0 0 24px rgba(47,107,255,.35)",
        card: "0 8px 30px rgba(0,0,0,.45)",
      },
      fontFamily: { sans: ["Inter", "Segoe UI", "system-ui", "sans-serif"] },
    },
  },
  plugins: [scrollbar({ nocompatible: true })],
};
