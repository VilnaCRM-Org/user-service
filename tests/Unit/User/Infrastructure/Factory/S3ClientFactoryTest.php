<?php

declare(strict_types=1);

namespace App\Tests\Unit\User\Infrastructure\Factory;

use App\Tests\Unit\UnitTestCase;
use App\User\Infrastructure\Factory\S3ClientFactory;

final class S3ClientFactoryTest extends UnitTestCase
{
    public function testAwsClientUsesTheRegionAndVirtualHostedStyle(): void
    {
        $client = (new S3ClientFactory('eu-west-1', '', false))->create();

        $this->assertSame('eu-west-1', $client->getRegion());
        $this->assertSame('https://s3.eu-west-1.amazonaws.com', (string) $client->getEndpoint());
        $this->assertFalse($client->getConfig('use_path_style_endpoint'));
    }

    public function testCompatibleStoreUsesTheEndpointAndPathStyle(): void
    {
        $client = (new S3ClientFactory('us-east-1', 'http://minio.test:9000', true))->create();

        $this->assertSame('http://minio.test:9000', (string) $client->getEndpoint());
        $this->assertTrue($client->getConfig('use_path_style_endpoint'));
    }
}
