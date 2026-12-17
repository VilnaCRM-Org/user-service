<?php

declare(strict_types=1);

namespace App\Tests\Behat\UserGraphQLContext\Input;

/**
 */
final readonly class UpdateUserGraphQLMutationInput extends GraphQLMutationInput
{
    public function __construct(
        private string $id,
        private string $email,
        private string $password,
        private ?string $initials = null
    ) {
    }

    /**
     * @return array<string, string>
     */
    #[\Override]
    public function toArray(): array
    {
        $fields = [
            'id' => $this->id,
            'email' => $this->email,
            'password' => $this->password,
        ];

        if ($this->initials !== null) {
            $fields['initials'] = $this->initials;
        }

        return $fields;
    }
}
