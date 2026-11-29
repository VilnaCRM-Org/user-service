<?php

declare(strict_types=1);

namespace App\Tests\Unit\User\Infrastructure\Factory;

use App\Tests\Unit\UnitTestCase;
use App\User\Application\Transformer\PasskeyEncodingTransformer;
use App\User\Domain\Entity\PasskeyCredential;
use App\User\Infrastructure\Factory\PasskeyCredentialDescriptorFactory;
use DateTimeImmutable;

final class PasskeyCredentialDescriptorFactoryTest extends UnitTestCase
{
    private PasskeyEncodingTransformer $encoding;

    #[\Override]
    protected function setUp(): void
    {
        parent::setUp();

        $this->encoding = new PasskeyEncodingTransformer();
    }

    public function testCreatesPublicKeyDescriptorsWithDecodedCredentialIds(): void
    {
        $firstId = $this->faker->sha256();
        $secondId = $this->faker->sha256();

        $descriptors = (new PasskeyCredentialDescriptorFactory($this->encoding))
            ->createDescriptors([
                $this->createStoredCredential($firstId),
                $this->createStoredCredential($secondId),
            ]);

        self::assertCount(2, $descriptors);
        self::assertSame('public-key', $descriptors[0]->type);
        self::assertSame($firstId, $descriptors[0]->id);
        self::assertSame('public-key', $descriptors[1]->type);
        self::assertSame($secondId, $descriptors[1]->id);
    }

    public function testCreatesNoDescriptorsWithoutCredentials(): void
    {
        $factory = new PasskeyCredentialDescriptorFactory($this->encoding);

        self::assertSame([], $factory->createDescriptors([]));
    }

    private function createStoredCredential(string $rawCredentialId): PasskeyCredential
    {
        return new PasskeyCredential(
            $this->faker->uuid(),
            $this->faker->uuid(),
            $this->encoding->encode($rawCredentialId),
            '{}',
            $this->faker->words(2, true),
            new DateTimeImmutable()
        );
    }
}
