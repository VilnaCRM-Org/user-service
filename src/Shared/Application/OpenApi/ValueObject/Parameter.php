<?php

declare(strict_types=1);

namespace App\Shared\Application\OpenApi\ValueObject;

use App\Shared\Application\OpenApi\Enum\Requirement;

final readonly class Parameter
{
    /**
     * @param array<string|array<string, string|bool>>|string|int|bool|null $example
     * @param list<string>|string $type
     * @param list<string>|null $enum
     */
    public function __construct(
        public string $name,
        public string|array $type,
        public string|int|array|bool|null $example,
        public ?int $maxLength = null,
        public ?string $format = null,
        public Requirement $requirement = Requirement::REQUIRED,
        public ?string $pattern = null,
        public ?int $minItems = null,
        public ?array $enum = null
    ) {
    }

    public function isRequired(): bool
    {
        return $this->requirement->toBool();
    }
}
