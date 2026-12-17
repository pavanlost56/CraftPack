export function Engine() {
  return (
    <svg className="engine" viewBox="0 0 480 240" aria-hidden="true">
      <defs>
        <radialGradient id="copper">
          <stop stopColor="#ff752e" stopOpacity=".23" />
          <stop offset="1" stopColor="#ff752e" stopOpacity="0" />
        </radialGradient>
      </defs>
      <circle cx="230" cy="120" r="120" fill="url(#copper)" />
      <g stroke="currentColor" fill="none">
        {[1, -1].map((dir) => (
          <g key={dir} transform={`translate(230 120) scale(${dir} 1)`}>
            {Array.from({ length: 7 }, (_, i) => (
              <g key={i}>
                <path
                  className="circuit"
                  pathLength="1"
                  opacity=".55"
                  d={`M80 ${i * 10 - 30} h${24 + i * 4} l34 ${i * 18 - 54} h36`}
                />
                <circle cx={174 + i * 4} cy={i * 28 - 84} r="2.7" />
              </g>
            ))}
          </g>
        ))}
        <g transform="translate(230 120)">
          <circle r="99" strokeDasharray="1 5" />
          <circle r="68" strokeWidth="6" />
          {Array.from({ length: 32 }, (_, i) => (
            <path
              key={i}
              d="M-6 -77 0 -87 6 -77"
              transform={`rotate(${i * 11.25})`}
              fill="currentColor"
            />
          ))}
          <path
            d="M-39 -31H9Q40 -31 37 -9Q36 4 20 7Q33 10 32 22H43V32H17L12 14H-8V23H1V32H-39V22H-29V-21H-39ZM-8 -19V1H6Q18 1 18 -9T6 -19Z"
            fillRule="evenodd"
            fill="currentColor"
          />
        </g>
      </g>
    </svg>
  );
}
