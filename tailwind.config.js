/** @type {import('tailwindcss').Config} */
export default {
  content: [
    "./index.html",
    "./src/**/*.{js,ts,jsx,tsx}",
  ],
  darkMode: 'class',
  theme: {
    extend: {
      colors: {
        kick: {
          bg: "#101318",
          panel: "#151921",
          card: "#1B202A",
          hover: "#242B37",
          border: "#2E3542",
          bezel: "#434D5E",
          emerald: "#60E0B1",
          accent: "#4CE0AC",
          dark: "#247553",
          deep: "#162E25",
          danger: "#F05252",
          text: "#F2F5F8",
          muted: "#A8B1BE",
          subtle: "#6E7887"
        }
      },
      fontFamily: {
        sans: ['Segoe UI', 'Inter', '-apple-system', 'BlinkMacSystemFont', 'system-ui', 'sans-serif'],
      },
      boxShadow: {
        'emerald-glow': '0 0 16px -2px rgba(96, 224, 177, 0.35)',
        'emerald-sm': '0 0 8px -1px rgba(96, 224, 177, 0.25)',
        'card': '0 4px 16px -2px rgba(0, 0, 0, 0.45)',
      }
    },
  },
  plugins: [],
};
