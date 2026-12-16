/** Las letras RC en un solo trazo: la pierna de la R sigue y se convierte en la C. Mismo dibujo que public/icon.svg. */
export function Mark() {
  return (
    <svg className="mark" viewBox="2 10 115 80" aria-hidden="true">
      <path d="M3 11.5H20V24.5H13Q4.5 22 3 11.5Z" fill="currentColor" />
      <g fill="none" stroke="currentColor" strokeWidth="13" strokeLinejoin="round">
        <path d="M19.5 88V18H40a10 10 0 0 1 10 10V40a10 10 0 0 1-10 10H26" />
        <path d="M33 50 60.5 78.5a9 9 0 0 0 7 3H100a10 10 0 0 0 10-10V63" />
        <path d="M110 37V28a10 10 0 0 0-10-10H84a10 10 0 0 0-10 10V67" />
      </g>
    </svg>
  );
}
