<?php

declare(strict_types=1);

namespace App\Tests\Unit\Config;

use App\Tests\Unit\UnitTestCase;
use App\User\Domain\Entity\User;
use App\User\Domain\Exception\AvatarStorageException;
use App\User\Domain\Exception\InvalidAvatarException;
use Symfony\Component\Yaml\Yaml;

final class UserResourceAvatarConfigTest extends UnitTestCase
{
    public function testAvatarExceptionsAreMappedToHttpStatuses(): void
    {
        $resource = $this->resource();

        $this->assertSame(422, $resource['exceptionToStatus'][InvalidAvatarException::class]);
        $this->assertSame(503, $resource['exceptionToStatus'][AvatarStorageException::class]);
    }

    public function testUploadDocumentsTheUserSchemaAndStorageOutage(): void
    {
        $responses = $this->resource()['operations']['upload_avatar_http']['openapi']['responses'];

        $this->assertSame(
            '#/components/schemas/User-output',
            $responses[200]['content']['application/json']['schema']['$ref']
        );
        $this->assertArrayHasKey(503, $responses);
    }

    public function testNullValuesAreKeptSoAvatarUrlIsAlwaysPresent(): void
    {
        $context = $this->resource()['normalizationContext'];

        $this->assertFalse($context['skip_null_values']);
        $this->assertSame(['output'], $context['groups']);
    }

    /**
     * @return array<array-key, array<array-key, array<array-key, array<array-key, scalar|array<array-key, scalar|array<array-key, scalar>>>>>>
     */
    private function resource(): array
    {
        $config = Yaml::parseFile(__DIR__ . '/../../../config/api_platform/resources/User.yaml');

        return $config['resources'][User::class];
    }
}
