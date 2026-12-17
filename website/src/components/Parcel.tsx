// Isometric cutaway based on the zippered parcel in the desktop icon.
const gradients = {
  lid: ["#d5f8ff", "#63acff", "#2463ff", "#122dc4"],
  front: ["#528cff", "#0e44e1", "#071887", "#030936"],
  side: ["#5daaff", "#183fc2", "#041969", "#020727"],
  edge: ["#fff", "#b5ebff", "#427cff", "#174aff"],
  orange: ["#fff2ba", "#ffb042", "#ff7308", "#eb4000"],
  metal: ["#fff", "#cadfff", "#879fc8", "#fff", "#7791c5"],
};
const top =
  "M153 170 296 95Q314 86 333 94L491 160Q516 171 494 184L351 264Q333 274 311 265L152 193Q130 182 153 170Z";
const left =
  "M140 184Q142 189 154 195L310 266Q322 272 330 271V477Q319 477 309 472L157 398Q140 390 140 370Z";
const right =
  "M330 271Q341 271 352 265L496 185Q506 179 506 173V357Q506 376 489 386L350 471Q339 477 330 477Z";
export function Parcel({ compact = false }: { compact?: boolean }) {
  const prefix = compact ? "demo-" : "hero-";
  const paint = (name: string) => "url(#" + prefix + name + ")";
  return (
    <svg
      className="parcel"
      width="640"
      height="580"
      viewBox="0 0 640 580"
      role="img"
      aria-label="A glass archive cube with an orange zipper enclosing layered files"
    >
      <defs>
        {Object.entries(gradients).map(([id, colors]) => (
          <linearGradient
            key={id}
            id={prefix + id}
            x2={id === "orange" ? "100%" : "35%"}
            y2={id === "orange" ? "0%" : "100%"}
          >
            {colors.map((color, i) => (
              <stop
                key={i}
                offset={i / (colors.length - 1)}
                stopColor={color}
              />
            ))}
          </linearGradient>
        ))}
        <radialGradient id={prefix + "halo"}>
          <stop stopColor="#357aff" stopOpacity=".8" />
          <stop offset="1" stopColor="#115aff" stopOpacity="0" />
        </radialGradient>
        <linearGradient id={prefix + "gleam"}>
          <stop stopColor="#fff" stopOpacity=".8" />
          <stop offset=".12" stopColor="#88dcff" stopOpacity=".12" />
          <stop offset=".88" stopColor="#6eacff" stopOpacity=".08" />
          <stop offset="1" stopColor="#bcfaff" stopOpacity=".7" />
        </linearGradient>
        {!compact && (
          <clipPath id="parcel-mouth">
            <path d="M0 0H640V270H506V176L346 265Q330 274 311 265L140 184V270H0Z" />
          </clipPath>
        )}
      </defs>
      <ellipse
        cx="320"
        cy="486"
        rx="154"
        ry="16"
        fill={paint("halo")}
        opacity=".33"
      />
      <g className="cube">
        <g className="floating">
          <path
            d="M147 379 330 473 501 369"
            stroke="#104cff"
            strokeWidth="25"
            opacity=".18"
            fill="none"
          />
          <path d={top} fill="#092672" stroke="#97c5ff" strokeWidth="2" />
          <path d={left} fill={paint("front")} />
          <path d={right} fill={paint("side")} />
          {Array.from({ length: 6 }, (_, i) => (
            <g
              key={i}
              className="archiveSheet"
              data-start={121 + i * 25}
              transform={`translate(26 ${121 + i * 25}) scale(.92 .68)`}
            >
              <path
                d={top}
                fill="#02104c"
                stroke="#286dff"
                strokeWidth="4"
                transform="translate(0 6)"
              />
              <path d={top} fill="#143bc1" stroke="#c2f4ff" strokeWidth="2.5" />
              <path
                d="M155 193 313 265Q330 274 350 265L492 185"
                stroke="#5ac4ff"
                strokeWidth="6"
                opacity=".42"
                fill="none"
              />
            </g>
          ))}
          {[left, right].map((d, i) => (
            <g key={i}>
              <path
                d={d}
                fill={paint(i ? "side" : "front")}
                fillOpacity=".47"
                stroke={paint("edge")}
                strokeWidth="2.5"
              />
              <path d={d} fill={paint("gleam")} opacity=".54" />
            </g>
          ))}
          <g className="lid">
            <path
              d={top}
              fill="#0826af"
              stroke="#65beff"
              strokeWidth="2"
              transform="translate(0 9)"
            />
            <path
              d={top}
              fill={paint("lid")}
              stroke="#d6f6ff"
              strokeWidth="2"
            />
            <path
              d={top}
              fill={paint("gleam")}
              stroke="#fff"
              transform="translate(15 10) scale(.955 .95)"
              opacity=".65"
            />
            <path
              d="M146 187 311 264Q330 273 350 263L500 180"
              fill="none"
              stroke="#9ddfff"
              strokeWidth="5"
              opacity=".18"
            />
            <path
              d="M153 190 311 262Q330 271 350 261L497 179"
              stroke="white"
              strokeWidth="1.7"
              fill="none"
            />
            <path
              d="M210 219 378 113 419 130 249 237V246L210 228Z"
              fill={paint("orange")}
              stroke="#ffd38a"
            />
            <path
              d="M230 235V229L398 122"
              fill="none"
              stroke="#a13800"
              strokeWidth="14"
            />
            {Array.from({ length: 23 }, (_, i) => (
              <path
                key={i}
                transform={`translate(${230 + i * 7.45} ${229 - i * 4.72})`}
                d={i % 2 ? "M-13 -6 3 1" : "M-3 -1 13 6"}
                stroke="#ffdc8a"
                strokeWidth="3.8"
              />
            ))}
          </g>
          <path d="M330 280V468" stroke="#d2f3ff" strokeWidth="1.8" />
          <path d="M208 228 250 246V443L208 423Z" fill={paint("orange")} />
          <path d="M230 433V238" stroke="#8e2e00" strokeWidth="18" />
          <path
            className="opening"
            d="M230 237V432"
            stroke="#050e34"
            strokeWidth="13"
            strokeDasharray="195"
            strokeDashoffset="195"
          />
          {Array.from({ length: 21 }, (_, i) => (
            <path
              key={i}
              className={i % 2 ? "tooth" : "tooth even"}

              transform={`translate(230 ${240 + i * 9.4}) skewY(25)`}
              d={i % 2 ? "M-14 0H3" : "M-3 0H14"}
              stroke="#ffdb80"
              strokeWidth="6.4"
            />
          ))}
          <g className="slider">
            <rect
              className="grip"
              x="182"
              y="235"
              width="88"
              height="146"
              rx="24"
              fill="transparent"
            />
            <path
              className="pullCue"
              d="M200 366l11 10 11-10m-22 11 11 10 11-10"
              stroke="white"
              strokeWidth="3"
              strokeLinecap="round"
              fill="none"
            />
            <g transform="translate(230 266) skewY(21)">
              <rect
                x="-20"
                y="-18"
                width="40"
                height="48"
                rx="10"
                fill="#842a06"
              />
              <rect
                x="-22"
                y="-23"
                width="40"
                height="48"
                rx="9"
                fill={paint("orange")}
                stroke="#ffe29f"
                strokeWidth="2"
              />
              <rect
                x="-10"
                y="-15"
                width="17"
                height="28"
                rx="7"
                fill="#6b2904"
              />
              <g transform="rotate(12)">
                <g className="tabMetal">
                  <path
                    id={prefix + "pull"}
                    fillRule="evenodd"
                    d="M-11 14Q-10 6 0 6T11 14L25 76Q27 88 16 88H-16Q-27 88 -25 76ZM-10 55 -14 76H14L10 55Z"
                    fill="#192365"
                    transform="translate(4 6)"
                  />

                  <path
                    fillRule="evenodd"
                    d="M-11 14Q-10 6 0 6T11 14L25 76Q27 88 16 88H-16Q-27 88 -25 76ZM-10 55 -14 76H14L10 55Z"
                    fill={paint("metal")}
                    stroke="#ecf7ff"
                    strokeWidth="2"
                  />
                </g>
              </g>
              <rect
                x="-7"
                y="-12"
                width="10"
                height="32"
                rx="5"
                fill={paint("metal")}
              />
            </g>
          </g>
        </g>
      </g>
      <g clipPath={compact ? undefined : "url(#parcel-mouth)"}>
        {!compact &&
          ["TXT", "PNG", "JS"].map((name, i) => (
            <g key={name} className="looseFile" opacity="0">
              <path
                d="M0 6Q0 0 6 0H39L58 19V68Q58 75 51 75H6Q0 75 0 68Z"
                fill="#ebf4ff"
                stroke="#9ac3ff"
                strokeWidth="2"
              />
              <path d="M39 0V19H58" fill="#82adff" />
              {i === 1 ? (
                <path d="M7 38L20 22L29 32L36 26L50 38Z" fill="#3972d4" />
              ) : (
                <path d="M10 27H44M10 34H34" stroke="#628bd3" strokeWidth="3" />
              )}
              <rect
                x="-4"
                y="43"
                width="51"
                height="22"
                rx="4"
                fill={["#1645ad", "#bb4900", "#1162ca"][i]}
              />
              <text
                x="21"
                y="59"
                fontSize="15"
                textAnchor="middle"
                fontWeight="700"
                fill="#fff"
              >
                {name}
              </text>
            </g>
          ))}
      </g>
    </svg>
  );
}
