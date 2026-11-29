<?php

declare(strict_types=1);

namespace App\Shared\Application\OpenApi\Factory\Schema;

use App\Shared\Application\OpenApi\ValueObject\Parameter;

final readonly class ParameterSchemaFactory
{
    public function __construct(
        private ArraySchemaFactory $arraySchemaFactory
    ) {
    }

    /**
     * @return array<string, string|int|array<string, string>>
     */
    public function create(Parameter $param): array
    {
        if ($param->type === 'array') {
            return $this->arraySchemaFactory->create($param);
        }

        /** @var array<string, string|int|array<string>|list<string>> $filtered */
        $filtered = array_filter(
            [
                'type' => $param->type,
                'minLength' => $param->minLength,
                'maxLength' => $param->maxLength,
                'format' => $param->format,
                'pattern' => $param->pattern,
                'enum' => $param->enum,
            ],
            static fn ($value) => $value !== null
        );

        return $filtered;
    }
}
